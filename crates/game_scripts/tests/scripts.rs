// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts can do to a world, and what they can't.

mod common;

use common::{LONG, log::logged};
use debug_shapes::{Board, MAX_SHAPES, SCRIPTS, Shape};
use game_scripts::Times;
use physics_api::{
    BadStart, Bounds, Command, Contact, Physics, PlayerState, Pose, Touched, WaterHere, Wet,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use world::{
    Carrier, Detail, Light, MapEntity, Message, OngoingSound, Owner, Player, PlayerId, Sight,
    Sighted, Vec3, World,
};

/// For tests of something else than time.
const NO_HURRY: Times = Times {
    step: LONG,
    call: LONG,
};

fn world(scripts: &[(&str, &str)]) -> World {
    world_with(scripts, NO_HURRY)
}

fn world_with(scripts: &[(&str, &str)], times: Times) -> World {
    let (types, errors) = common::types(scripts, times);
    assert!(errors.is_empty(), "{errors:?}");
    World::new(types, Duration::from_millis(10))
}

/// Defines the type `test` with the text `result`, and runs this at every tick.
fn at_every_tick(code: &str) -> String {
    format!(
        "entity_type('test', 'For tests')
        state('result', '', 'What happened')
        state('number', 0, 'Anything')
        function tick(self) {code} end"
    )
}

/// What this code leaves in `result` after one step.
fn result(code: &str) -> String {
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let id = world.create("test").unwrap();
    let door = world.create("door").unwrap();
    world.set_name(door, "gate").unwrap();
    world.step();
    world.get(id, "result").unwrap()
}

/// What the message is when this code fails.
fn mistake(code: &str) -> String {
    let code = format!("local _, why = pcall(function() {code} end) set(self, 'result', why)");
    result(&code)
}

#[test]
fn a_type_looks_like_one_of_the_engine() {
    let script = "entity_type('lantern', 'Shines')
        needs_shapes()
        property('power', 60, 'In watts')
        property('at', vector.create(1, 2, 3), 'Where')
        property('on', true, 'Shines at first')
        property('friend', nil, 'Another lamp')
        links('target', 'What it starts')
        state('count', 0, 'How often')
        function activated(self) end
        function used(self) end
        function timer(self) end";
    let world = world(&[("lamp.luau", script)]);
    let lamp = world.types().get("lantern").unwrap();
    assert!(lamp.is_activatable() && lamp.does_need_shapes());
    let properties: Vec<_> = lamp.properties().iter().map(|p| p.name.as_str()).collect();
    let expected = [
        "power", "at", "on", "friend", "target", "count", "use", "timer",
    ];
    assert_eq!(properties, expected);
}

#[test]
fn a_map_can_only_write_what_a_script_allows() {
    let script = "entity_type('crate', 'Breaks')
        property('pieces', 'wood', 'What it breaks into')
        choices('pieces', 'wood glass')
        property('strength', 5, 'How much it takes')
        range('strength', 1, 10)";
    let mut world = world(&[("crate.luau", script)]);
    let entity = |pieces, strength| MapEntity {
        type_name: "crate",
        properties: vec![("pieces", pieces), ("strength", strength)],
        body: None,
    };
    let warnings = world.create_from_map(&[entity("glass", "20"), entity("stone", "2")]);
    let messages: Vec<_> = warnings.first.iter().map(|w| w.to_string()).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains(r#""wood", "glass""#), "{messages:?}");
}

#[test]
fn mistakes_in_what_a_property_allows_are_named() {
    let before = "entity_type('test', 'x')
        property('text', 'a', 'x') property('number', 5, 'x') property('at', vector.zero, 'x')
        property('on', true, 'x') links('target', 'x') state('count', 0, 'x')\n";
    let many = "string.rep('b', 65)";
    let checks = [
        ("choices('gone', 'a')", "there is no property `gone` yet"),
        ("choices('text', ' ')", "`names` needs 1 to 64 names"),
        (
            "local all = {} for i = 1, 65 do all[i] = 'a' .. i end
            choices('text', table.concat(all, ' '))",
            "`names` needs 1 to 64 names",
        ),
        ("choices('text', 'a b a')", "the choice `a` is there twice"),
        (
            &format!("choices('text', 'a ' .. {many})"),
            "a choice can have 64 bytes",
        ),
        (
            "choices('text', 'b c')",
            "its default is none of its choices",
        ),
        ("choices('number', '5 6')", "only a text has choices"),
        (
            "choices('text', 'a b', {'First'})",
            "`descriptions` needs one text for each choice: 2, not 1",
        ),
        (
            "choices('text', 'a', {string.rep('a', 1025)})",
            "a text can have 1024 bytes",
        ),
        ("choices('target', 'a')", "`target` has names of entities"),
        ("range('count', 0, 1)", "maps can't set `count`"),
        (
            "range('number', 6, 9)",
            "its default is outside of its range",
        ),
        ("range('at', 9, 6)", "`low` can't be above `high`"),
        ("range('number', 0, 1 / 0)", "finite"),
        ("range('on', 0, 1)", "only numbers have a range"),
        (
            "unit('number', '')",
            "a unit needs a text of up to 16 bytes",
        ),
        (
            &format!("unit('number', {many})"),
            "a unit needs a text of up to 16 bytes",
        ),
        ("unit('number', 'm', 0)", "its step must be more than 0"),
        ("unit('text', 'm')", "a text has no range"),
        (
            "means('text', 'colour')",
            "one of `material`, `sound`, `music`, `color`, `place`, `way`, `facing`, `model`",
        ),
        (
            "means('text', 'color')",
            "`color`, `place` and `way` a vector",
        ),
        ("icon('Light bulb')", "an icon needs small letters"),
        (&format!("icon({many})"), "at most 64"),
    ];
    for (code, why) in checks {
        let source = format!("{before}{code}");
        let (types, errors) = common::types(&[("test.luau", &source)], NO_HURRY);
        assert!(types.get("test").is_none(), "{code}");
        assert_eq!(errors.len(), 1, "{code}: {errors:?}");
        let error = &errors[0];
        assert!(error.contains(why), "{code}: {error}");
        assert!(error.starts_with("test.luau:"), "{code}: {error}");
    }
    let late = mistake("range('number', 0, 1)");
    assert!(late.contains("only works outside every function"), "{late}");
}

#[test]
fn a_type_knows_the_file_of_its_script() {
    let files = [
        ("scripts/own.luau", "entity_type('own', 'x')"),
        (
            "packages/a.package/scripts/lamp.luau",
            "entity_type('lantern', 'x')",
        ),
    ];
    let (types, _) = common::types(&files, NO_HURRY);
    let script = |name| types.get(name).unwrap().script();
    assert_eq!(
        [script("own"), script("lantern")],
        files.map(|(f, _)| Some(f))
    );
    assert_eq!(script("door"), None);
}

#[test]
fn maps_set_properties_and_links_are_checked() {
    let script = "entity_type('bell', 'Rings')
        property('tone', 1, 'How high')
        state('rung', false, 'Whether it has')
        links('target', 'What it starts')
        function tick(self) end";
    let mut world = world(&[("bell.luau", script)]);
    let bell = |properties| MapEntity {
        type_name: "bell",
        properties,
        body: None,
    };
    let warnings = world.create_from_map(&[
        bell(vec![("name", "a"), ("tone", "3"), ("target", "b none")]),
        bell(vec![("name", "b"), ("rung", "true")]),
    ]);
    let messages: Vec<_> = warnings.first.iter().map(|w| w.to_string()).collect();
    assert_eq!(
        messages,
        [
            r#"map entity 0: "target" refers to "b", which can't be activated"#,
            r#"map entity 0: "target" refers to "none", which does not exist"#,
            r#"map entity 1: "bell" has no property "rung""#,
        ]
    );
    let a = world.find("a").next().unwrap();
    assert_eq!(world.get::<f64>(a, "tone").unwrap(), 3.0);
}

#[test]
fn mistakes_in_a_definition_leave_out_only_that_script() {
    let good = "entity_type('good', 'Works')";
    let files = [
        ("a.luau", "property('speed', 1, 'x')"),
        ("b.luau", "\nentity_type('Big Name', 'x')"),
        ("c.luau", "entity_type('c', 'x')\nentity_type('d', 'x')"),
        (
            "e.luau",
            "entity_type('e', 'x')\n\nproperty('timer', 1, 'x')",
        ),
        ("f.luau", "local x = 1"),
        ("g.luau", good),
        ("h.luau", good),
        ("i.luau", "entity_type('door', 'x')"),
        ("j.luau", "entity_type('j', 'x')\nlog('hello')"),
        ("k.txt", "Read me"),
        (
            "l.luau",
            "entity_type('l', 'x') for i = 1, 129 do property('p' .. i, 1, 'x') end",
        ),
        (
            "m.luau",
            "entity_type('m', 'x') state('s', string.rep('a', 1025), 'x')",
        ),
        (
            "o.luau",
            "entity_type('o', 'x') share('count') state('count', 0, 'x')",
        ),
        (
            "p.luau",
            "entity_type('p', 'x') state('friend', nil, 'x') share('friend')",
        ),
        ("n.toy", "entity_type \"n\"\n"),
    ];
    let (types, errors) = common::types(&files, NO_HURRY);
    let expected = [
        "a.luau:1: `property`: call `entity_type` first",
        "b.luau:2: `entity_type`: a name needs small letters, digits and `_`, at most 64, and a letter first",
        "c.luau:2: `entity_type`: a file defines one entity type, because its functions, such as `used`, are those of `c`: give `d` a file of its own",
        "e.luau:3: `property`: the engine has a property `timer` of its own",
        "f.luau: the script does not call `entity_type`, so it defines nothing",
        "h.luau: can't register entity type \"good\": the name is already taken by g.luau",
        "i.luau: can't register entity type \"door\": the name is already taken",
        "j.luau:2: `log`: this only works in a function that the engine calls",
        "k.txt: no language in this build reads this file",
        "l.luau:1: `property`: a type can have 128 properties",
        "m.luau:1: `state`: a text can have 1024 bytes",
        "o.luau:1: `share`: there is no property `count` before this line",
        "p.luau:1: `share`: `friend` is for an entity, which means nothing to players",
        "n.toy:1: `entity_type`: `description` is missing, it must be: text",
    ];
    assert_eq!(errors, expected);
    assert!(types.get("good").is_some());
}

#[test]
fn the_types_of_a_project_win_over_those_of_packages() {
    let good = "entity_type('good', 'Works')";
    let files = [
        ("scripts/z.luau", "entity_type('good', 'Own')"),
        ("packages/a.package/scripts/a.luau", good),
        (
            "packages/a.package/scripts/b.luau",
            "entity_type('lantern', 'First')",
        ),
        (
            "packages/b.package/scripts/c.luau",
            "entity_type('lantern', 'Second')",
        ),
    ];
    let (types, errors) = common::types(&files, NO_HURRY);
    let description = |name| types.get(name).unwrap().description();
    assert_eq!(
        [description("good"), description("lantern")],
        ["Own", "First"]
    );
    let expected = "packages/b.package/scripts/c.luau: can't register entity type \"lantern\": \
        the name is already taken by packages/a.package/scripts/b.luau";
    assert_eq!(errors, [expected]);
}

#[test]
fn the_functions_of_the_engine_do_what_they_say() {
    let checks = [
        ("name(find('gate'))", "gate"),
        ("tostring(find('nobody'))", "nil"),
        ("tostring(#find_all('nobody'))", "0"),
        ("tostring(find_all('gate')[1] == find('gate'))", "true"),
        ("tostring(#players())", "0"),
        ("tostring(user(self))", "nil"),
        ("tostring(get(find('gate'), 'speed'))", "2"),
        ("tostring(exists(self))", "true"),
        ("tostring(time())", "0"),
        ("shine(find('gate'))", "z"),
        ("tostring(strength(find('gate')))", "1"),
    ];
    for (code, expected) in checks {
        let found = result(&format!("set(self, 'result', {code})"));
        assert_eq!(found, expected, "{code}");
    }
    let changed = result(
        "local gate = find('gate')
        set(gate, 'speed', 5)
        local other = create('test', 'second')
        remove(gate)
        set(self, 'result', `{get(find('second'), 'number')} {exists(gate)} {name(other)}`)",
    );
    assert_eq!(changed, "0 false second");
    let random = result(
        "for i = 1, 100 do
            local n = random(-2, 3)
            assert(n >= -2 and n < 3)
        end
        set(self, 'result', if random(0, 1) ~= random(0, 1) then 'ok' else 'the same')",
    );
    assert_eq!(random, "ok");
}

#[test]
fn hostile_calls_are_refused() {
    let long = "string.rep('a', 1025)";
    for (code, expected) in [
        ("set(self, 'number', 'text')", "holds a number"),
        ("set(self, 'number', nil)", "holds a number"),
        ("set(self, 'number', 0/0)", "not a finite number"),
        ("set(self, 'speed', 1)", "has no property \"speed\""),
        (&format!("set(self, 'result', {long})"), "1024 bytes"),
        (&format!("create('test', {long})"), "1024 bytes"),
        (&format!("log({long})"), "1024 bytes"),
        (
            "set(find('gate'), 'away', true)",
            "only the engine can change its state `away`",
        ),
        (
            "set_timer(find('gate'), 1)",
            "only the engine can set its timer",
        ),
        ("set_shine(self, 'On')", "1 to 32 letters"),
        ("set_strength(self, 1.5)", "from -1 to 1"),
        ("set_strength(self, 0, -1)", "from 0 to 600 seconds"),
        ("set_shine(self, '')", "1 to 32 letters"),
        ("set_shine(self, string.rep('a', 33))", "1 to 32 letters"),
        (
            "local a = create('test') remove(a) shine(a)",
            "no longer exists",
        ),
        (
            "local a = create('test') remove(a) set_strength(a, 0)",
            "no longer exists",
        ),
        (
            "local a = create('test') remove(a) strength(a)",
            "no longer exists",
        ),
        (
            "local a = create('test') remove(a) set_shine(a, 'z')",
            "no longer exists",
        ),
        ("set_timer(self, 1)", "no function `timer`"),
        ("activate(self)", "a `test` can't be activated"),
        ("activate_links(self, 'number')", "holds a number"),
        ("offset(self)", "has no shapes"),
        ("move_to(self, vector.zero, 1)", "has no shapes"),
        ("create('dragon')", "no entity type"),
        (
            "local a = create('test') remove(a) name(a)",
            "no longer exists",
        ),
        ("set(self, 'number', { 1 })", "can't remember a list"),
        ("place(self)", "has no shapes"),
        ("players(nil, 5)", "`distance` needs a place"),
        ("players(self)", "`near` must be: vector, not: entity"),
        ("is_playing(self)", "must be: player, not: entity"),
        ("push(nil, vector.zero)", "`player` is missing"),
        (
            "trace(vector.zero, vector.create(0, 0, 1001))",
            "further than 1000 metres",
        ),
        (
            "trace(vector.zero, vector.create(3e38, -3e38, 0))",
            "further than 1000 metres",
        ),
        ("trace(vector.zero, vector.zero / 0)", "not a finite number"),
        ("play_sound('../secret', vector.zero)", "small letters"),
        ("play_sound('', vector.zero)", "small letters"),
        ("play_sound(string.rep('a', 33), vector.zero)", "at most 32"),
        ("play_sound('a', 5)", "`at` must be: vector or entity"),
        ("play_sound('a', self)", "has no shapes"),
        ("play_sound('a', vector.create(1e30, 0, 0))", "too far"),
        ("play_sound('a', vector.zero, 0)", "from more than 0"),
        ("play_sound('a', vector.zero, 1e300)", "from more than 0"),
        ("flash_screen(vector.create(256, 0, 0), 1)", "from 0 to 255"),
        ("flash_screen(vector.zero, 0)", "more than 0 to 60 seconds"),
        ("cover_screen(vector.create(0, -1, 0), 1)", "from 0 to 255"),
        ("cover_screen(vector.zero, 61)", "more than 0 to 60 seconds"),
        ("shake_screen(vector.zero, 11, 1)", "10 degrees"),
        ("shake_screen(vector.zero, 1, 1, 1e300)", "1000 metres"),
        ("shake_screen(vector.create(1e30, 0, 0), 1, 1)", "too far"),
        ("show_message('', 1)", "needs a text"),
        ("show_message(string.rep('a', 201), 1)", "200 bytes"),
        ("show_message('a', 61)", "60 seconds"),
        ("show_message('a', 1, self)", "must be: player"),
        ("tell('')", "1 to 64 bytes"),
        ("tell(string.rep('a', 65))", "1 to 64 bytes"),
        ("tell('a', 1, string.rep('a', 257))", "256 bytes"),
        ("tell('a', { 1 })", "can't hold a list"),
        ("tell('a', 0/0)", "not a finite number"),
        ("tell('a', 1, 2, 3, 4, 5, 6, 7, 8, 9)", "takes 9 inputs"),
        ("strike(self, -1)", "from 0 to 1000000"),
        ("strike(self, 1e300)", "from 0 to 1000000"),
        (
            "local a = create('test') remove(a) strike(a, 1)",
            "no longer exists",
        ),
        ("player_trace(self, vector.one, 1)", "must be: player"),
        (
            "play_sound('a', vector.zero, 9, '../a')",
            "the name of a material",
        ),
        (
            "play_sound('a', vector.zero, 9, '')",
            "the name of a material",
        ),
        ("play_sound('a', vector.zero, 9, 5)", "text"),
        ("random(1, 0)", "above"),
        ("random(-1.7e308, 1.7e308)", "too far"),
        ("property('late', 1, 'x')", "outside every function"),
        ("save_game('../quick')", "`name` needs"),
        // Windows can't have such a file.
        ("save_game('aux')", "`name` needs"),
        ("load_game('A')", "`name` needs"),
        ("change_map('/etc/passwd')", "`map` needs"),
        (&format!("change_map('maps/a.map', {long})"), "1024 bytes"),
        ("keep('', 1)", "`name` needs"),
        ("server_rule('Round')", "`name` needs"),
        ("keep('a', self)", "can't be kept"),
        ("keep('a', {1})", "can't be kept"),
        ("keep('a', 0/0)", "finite"),
        ("keep('a', string.rep('a', 257))", "256 bytes"),
    ] {
        let found = mistake(code);
        assert!(found.contains(expected), "{code}: {found}");
    }
}

#[test]
fn a_script_gets_the_rules_of_the_server() {
    let code = "set(self, 'result', `{server_rule('minutes') or 10} {server_rule('fire')} \
        {server_rule('greeting')} {server_rule('other')}`)";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let id = world.create("test").unwrap();
    let told = |world: &mut World| {
        world.step();
        world.get::<String>(id, "result").unwrap()
    };
    assert_eq!(told(&mut world), "10 nil nil nil");
    world.set_rule("minutes", Some(2.5.into())).unwrap();
    world.set_rule("fire", Some(false.into())).unwrap();
    world.set_rule("greeting", Some("hello".into())).unwrap();
    assert_eq!(told(&mut world), "2.5 false hello nil");
}

#[test]
fn scripts_cannot_fill_the_world() {
    let script = "entity_type('rabbit', 'x')
        state('first', false, 'x')
        function tick(self)
            if get(self, 'first') then for i = 1, 100 do create('rabbit') end end
        end";
    let mut world = world(&[("rabbit.luau", script)]);
    let first = world.create("rabbit").unwrap();
    world.set(first, "first", true).unwrap();
    let log = logged(|| (0..200).for_each(|_| world.step()));
    assert_eq!(world.count(), 4096);
    assert!(log.contains("the world has 4096 entities already"), "{log}");
}

#[test]
fn huge_times_and_distances_do_no_harm() {
    let script = "entity_type('far', 'x')
        state('set', false, 'x')
        state('count', 0, 'x')
        function tick(self)
            move_to(self, vector.create(1e38, -1e38, 0), 1e300, 1e300)
            move_to(self, vector.create(1e38, -1e38, 0), -1)
            turn_to(self, 1e300, 1e300, 1e300)
            turn_to(self, -1e300)
            turn_to(self, turned(self), -1)
            players(vector.create(1e38, -1e38, 0), 1e300)
            set(self, 'count', get(self, 'count') + 1)
        end
        function timer(self) set(self, 'count', -1000) end
        function activated(self)
            set_timer(self, 1e300)
            set_timer(self, 1.7e308)
            set(self, 'set', true)
        end";
    let mut world = world(&[("far.luau", script)]);
    let bounds = physics_api::Bounds {
        min: Vec3::ZERO,
        max: Vec3::ONE,
    };
    let far = MapEntity {
        type_name: "far",
        properties: vec![("name", "far")],
        body: Some(world::Body::new(0, bounds)),
    };
    world.create_from_map(&[far]);
    let id = world.find("far").next().unwrap();
    world.activate(id).unwrap();
    for _ in 0..5 {
        world.step();
    }
    assert_eq!(world.get::<f64>(id, "count").unwrap(), 5.0);
    assert!(world.get::<bool>(id, "set").unwrap());
}

#[test]
fn a_timer_runs_out_once_and_can_be_stopped() {
    let script = "entity_type('clock', 'x')
        state('rings', 0, 'x')
        function activated(self) set_timer(self, 0.05) end
        function timer(self) set(self, 'rings', get(self, 'rings') + time()) end";
    let stopped = "entity_type('stopped', 'x')
        state('rings', 0, 'x')
        function activated(self) set_timer(self, 0.05) set_timer(self) end
        function timer(self) set(self, 'rings', 1) end";
    let mut world = world(&[("a.luau", script), ("b.luau", stopped)]);
    let [clock, stopped] = ["clock", "stopped"].map(|name| world.create(name).unwrap());
    for id in [clock, stopped] {
        world.activate(id).unwrap();
    }
    for _ in 0..100 {
        world.step();
    }
    // Set in step 0, and a step takes 0.01 seconds.
    assert!((world.get::<f64>(clock, "rings").unwrap() - 0.05).abs() < 1e-9);
    assert_eq!(world.get::<f64>(stopped, "rings").unwrap(), 0.0);
}

#[test]
fn a_mistake_ends_only_that_call_and_names_the_line() {
    let script = "entity_type('clumsy', 'x')
        state('steps', 0, 'x')
        function tick(self)
            set(self, 'steps', get(self, 'steps') + 1)
            local x = nil + 1
        end";
    let mut world = world(&[
        ("scripts/clumsy.luau", script),
        (
            "scripts/fine.luau",
            &at_every_tick("set(self, 'number', get(self, 'number') + 1)"),
        ),
    ]);
    let clumsy = world.create("clumsy").unwrap();
    let fine = world.create("test").unwrap();
    let log = logged(|| (0..50).for_each(|_| world.step()));
    assert_eq!(world.get::<f64>(clumsy, "steps").unwrap(), 50.0);
    assert_eq!(world.get::<f64>(fine, "number").unwrap(), 50.0);
    assert_eq!(
        log.matches("scripts/clumsy.luau:5: attempt").count(),
        1,
        "{log}"
    );
}

#[test]
fn a_script_over_its_limits_rests_and_the_others_go_on() {
    let endless = "while true do end";
    let huge = "string.rep('a', 1e8)";
    for (code, reason, call) in [
        (endless, "it took too long", Duration::from_millis(50)),
        (huge, "it used too much memory", LONG),
    ] {
        let bad = format!(
            "entity_type('test', 'x')
            state('number', 0, 'x') state('works', false, 'x')
            function tick(self)
                set(self, 'number', get(self, 'number') + 1)
                if not get(self, 'works') then {code} end
            end"
        );
        let good = at_every_tick("set(self, 'number', get(self, 'number') + 1)");
        let good = good.replace("'test'", "'good'");
        let mut world = world_with(
            &[("scripts/bad.luau", &bad), ("scripts/good.luau", &good)],
            Times { step: LONG, call },
        );
        let bad = world.create("test").unwrap();
        let good = world.create("good").unwrap();
        let log = logged(|| (0..20_000).for_each(|_| world.step()));
        // After 2, 4, 8 steps and so on, up to 4096. Fewer if the computer is so
        // busy that starting takes too long as well.
        let starts: f64 = world.get(bad, "number").unwrap();
        assert!((3.0..=15.0).contains(&starts), "{starts}");
        assert!(
            log.contains(&format!("scripts/bad.luau:5: stopped, because {reason}")),
            "{log}"
        );
        assert!(log.lines().count() <= 5, "{log}");
        assert_eq!(world.get::<f64>(good, "number").unwrap(), 20_000.0);

        // It is not stopped for good, and remembers what it did.
        world.set(bad, "works", true).unwrap();
        (0..10_000).for_each(|_| world.step());
        assert!(world.get::<f64>(bad, "number").unwrap() > starts + 1000.0);
    }
}

#[test]
fn many_slow_scripts_share_the_time_of_a_step() {
    let scripts: Vec<_> = (0..100)
        .map(|i| {
            let source = format!(
                "entity_type('slow{i}', 'x')
                state('steps', 0, 'x')
                function tick(self)
                    for i = 1, 5000 do local x = i end
                    set(self, 'steps', get(self, 'steps') + 1)
                end"
            );
            (format!("{i}.luau"), source)
        })
        .collect();
    let scripts: Vec<_> = scripts.iter().map(|(a, b)| (&**a, &**b)).collect();
    let times = Times {
        call: LONG,
        ..Times::default()
    };
    let mut world = world_with(&scripts, times);
    let ids: Vec<_> = (0..100)
        .map(|i| world.create(&format!("slow{i}")).unwrap())
        .collect();
    let steps = |world: &World| -> Vec<f64> {
        let steps = ids.iter().map(|id| world.get(*id, "steps").unwrap());
        steps.collect()
    };
    let ran = |world: &World| steps(world).iter().filter(|steps| **steps > 0.0).count();
    world.step();
    let first = ran(&world);
    assert!((1..100).contains(&first), "{first} ran in the first step");
    // Even if only one runs in each step.
    let log = logged(|| (0..101).for_each(|_| world.step()));
    assert_eq!(ran(&world), 100);
    assert!(log.contains("the scripts are too slow"), "{log}");
    // Nobody gets more turns than others.
    let steps = steps(&world);
    let most = steps.iter().copied().fold(0.0, f64::max);
    assert!(steps.iter().all(|steps| steps + 1.0 >= most), "{steps:?}");
}

#[test]
fn a_project_full_of_scripts_has_memory_for_each() {
    let code = "local t = {} for i = 1, 5000 do t[i] = i end set(self, 'number', #t)";
    let source = at_every_tick(code);
    let name = |i| format!("test{i}");
    let scripts: Vec<_> = (0..project::MAX_SCRIPTS)
        .map(|i| {
            (
                format!("{i}.luau"),
                source.replace("'test'", &format!("'{}'", name(i))),
            )
        })
        .collect();
    let scripts: Vec<_> = scripts.iter().map(|(a, b)| (&**a, &**b)).collect();
    let mut world = world(&scripts);
    let ids: Vec<_> = (0..scripts.len())
        .map(|i| world.create(&name(i)).unwrap())
        .collect();
    world.step();
    for id in ids {
        assert_eq!(world.get::<f64>(id, "number").unwrap(), 5000.0);
    }
}

#[test]
fn an_entity_can_remove_itself() {
    let script = "entity_type('brief', 'x')
        function activated(self) remove(self) end
        function tick(self) end";
    let mut world = world(&[("brief.luau", script)]);
    let id = world.create("brief").unwrap();
    world.activate(id).unwrap();
    let log = logged(|| world.step());
    assert!(!world.contains(id));
    assert_eq!(log, "");
}

#[test]
fn scripts_cannot_fill_the_log() {
    let code = "for i = 1, 30 do log(`line {i}\\nERROR fake`) end";
    let mut world = world(&[("scripts/loud.luau", &at_every_tick(code))]);
    world.create("test").unwrap();
    let log = logged(|| (0..100).for_each(|_| world.step()));
    assert_eq!(log.lines().count(), 101, "{log}");
    let first = log.lines().next().unwrap();
    assert!(
        first.contains(r#"script="scripts/loud.luau" line=4 text="line 1\nERROR fake""#),
        "{first}"
    );
}

/// Someone who stands with their feet there and looks along the first axis.
fn player(id: u64, at: [f32; 3]) -> Player {
    let state = PlayerState::at(at.into());
    Player::new(PlayerId::from_bits(id), state, Vec3::X)
}

#[test]
fn players_are_listed_by_how_close_they_are() {
    let code = "local near = vector.create(10, 0, 0)
        local list = {}
        for _, distance in { 1e300, 7, 1, 0.1, -1 } do
            table.insert(list, #players(near, distance))
        end
        local first = player_place(players(near)[1])
        set(self, 'result', `{table.concat(list, ' ')}, {first.x}`)";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let id = world.create("test").unwrap();
    // Their bodies are 0.81 metres wide.
    world.set_players(vec![
        player(1, [0.0, 0.0, 0.0]),
        player(2, [4.0, 0.0, 0.0]),
        player(3, [9.0, 0.0, 0.0]),
    ]);
    world.step();
    assert_eq!(world.get::<&str>(id, "result").unwrap(), "3 2 1 0 0, 9");
}

#[test]
fn a_script_puts_players_where_there_is_room() {
    let code = "local a, b = players()[1], players()[2]
        local there, up = vector.create(9, 0, 0), vector.create(0, 0, 1)
        local first = teleport(a, there, vector.create(0, 2, 5))
        local second = teleport(b, there)
        local _, why = pcall(teleport, a, there, up)
        set(self, 'result', `{first} {second} {player_place(a).x} {player_look(a).y > 0.999} {why}`)";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let id = world.create("test").unwrap();
    world.set_players(vec![player(1, [0.0; 3]), player(2, [4.0, 0.0, 0.0])]);
    world.step();
    let result: String = world.get(id, "result").unwrap();
    assert!(result.starts_with("true false 9 true "), "{result}");
    assert!(result.contains("straight up"), "{result}");
}

#[test]
fn a_player_who_left_is_never_taken_for_another() {
    let code = "seen = seen or players()[1]
        local left = is_playing(seen)
        local _, why = pcall(player_place, seen)
        local _, other = pcall(push, seen, vector.zero)
        local text = `{is_playing(seen)} {#players()} {seen == players()[1]}`
        set(self, 'result', if is_playing(seen) then text else `{text} {why} {other}`)";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let id = world.create("test").unwrap();
    let place = [0.0; 3];
    world.set_players(vec![player(1, place)]);
    world.press(id, PlayerId::from_bits(1)).unwrap();
    world.step();
    assert_eq!(world.get::<&str>(id, "result").unwrap(), "true 1 true");
    assert_eq!(world.user(id).unwrap(), Some(PlayerId::from_bits(1)));
    // Someone else takes the place at once.
    world.set_players(vec![player(2, place)]);
    world.step();
    let result: String = world.get(id, "result").unwrap();
    assert!(result.starts_with("false 1 false"), "{result}");
    assert_eq!(result.matches("this player has left").count(), 2);
    assert_eq!(world.user(id).unwrap(), None);
}

/// Where the shapes of an entity named `block` are at first.
const BLOCK: physics_api::Bounds = physics_api::Bounds {
    min: Vec3::ZERO,
    max: Vec3::ONE,
};

#[test]
fn a_script_hears_of_its_start_and_of_the_end_of_every_way() {
    let script = "entity_type('block', 'x')
        state('heard', '', 'x')
        local function hear(self, what)
            set(self, 'heard', `{get(self, 'heard')}{what}{offset(self).x} `)
        end
        function started(self) hear(self, 's') move_to(self, vector.one, 10) end
        function arrived(self) hear(self, 'a') end
        function activated(self) hear(self, '!') move_to(self, vector.zero, 10) end";
    let mut world = world(&[("block.luau", script)]);
    world.create_from_map(&[MapEntity {
        type_name: "block",
        properties: vec![("name", "block")],
        body: Some(world::Body::new(0, BLOCK)),
    }]);
    let id = world.find("block").next().unwrap();
    (0..30).for_each(|_| world.step());
    assert_eq!(world.get::<&str>(id, "heard").unwrap(), "s0 a1 ");
    // Back, once more to where it is already, and a way that something stops.
    for stop in [false, false, true] {
        if stop {
            world.set(id, "heard", "").unwrap();
            world.body_mut(id).unwrap().motion = physics_api::Motion::still(Vec3::ONE);
        }
        world.activate(id).unwrap();
        world.step();
        if stop {
            world.body_mut(id).unwrap().motion = physics_api::Motion::still(Vec3::X);
        }
        (0..30).for_each(|_| world.step());
    }
    assert_eq!(world.get::<&str>(id, "heard").unwrap(), "!1 ");
}

#[test]
fn a_script_turns_its_shapes_and_knows_how_far() {
    let script = "entity_type('block', 'x')
        state('angles', '', 'x')
        local function note(self, axis)
            local angle = math.round(turned(self, axis))
            set(self, 'angles', `{get(self, 'angles')}{angle} `)
        end
        function started(self)
            turn_to(self, 450, 450, 0.1, vector.one)
        end
        function arrived(self)
            note(self)
            -- Around another line from there, and at once.
            turn_to(self, -90, nil, nil, vector.zero, vector.create(5, 0, 0))
            set_timer(self, 0.1)
        end
        function timer(self)
            note(self, vector.create(1, 0, 0))
        end";
    let mut world = world(&[("block.luau", script)]);
    world.create_from_map(&[MapEntity {
        type_name: "block",
        properties: vec![("name", "block")],
        body: Some(world::Body::new(0, BLOCK)),
    }]);
    let id = world.find("block").next().unwrap();
    (0..90).for_each(|_| world.step());
    let corner = world.pose(id).unwrap().apply(Vec3::ONE);
    assert!(corner.distance(Vec3::new(1.0, 1.0, 1.0)) < 1e-4, "{corner}");
    (0..60).for_each(|_| world.step());
    assert_eq!(world.get::<&str>(id, "angles").unwrap(), "450 -90 ");
    // The first turn took the corner at 0 0 1 to 2 0 1, and the second one laid it down.
    let pose = world.pose(id).unwrap();
    let corner = pose.apply(Vec3::Z);
    assert!(corner.distance(Vec3::new(2.0, 1.0, 0.0)) < 1e-3, "{corner}");
}

#[test]
fn a_turn_needs_an_axis() {
    for (code, expected) in [
        (
            "turn_to(self, 90, 9, 0, nil, vector.zero)",
            "the axis can't be 0",
        ),
        ("turned(self, vector.zero)", "the axis can't be 0"),
        (
            "turn_to(self, 90, 9, 0, vector.create(1e9, 0, 0))",
            "near the map",
        ),
        ("turn_to(self, 90, nil, 1)", "`delay` needs a `speed`"),
    ] {
        let script = format!(
            "entity_type('block', 'x') state('why', '', 'x')
            function started(self)
                local _, why = pcall(function() {code} end)
                set(self, 'why', why)
            end"
        );
        let mut world = world(&[("block.luau", &script)]);
        world.create_from_map(&[MapEntity {
            type_name: "block",
            properties: vec![("name", "block")],
            body: Some(world::Body::new(0, BLOCK)),
        }]);
        world.step();
        let id = world.find("block").next().unwrap();
        let why: &str = world.get(id, "why").unwrap();
        assert!(why.contains(expected), "{code}: {why}");
    }
}

#[test]
fn a_script_hears_who_touches_it_or_steps_on() {
    let script = "entity_type('block', 'x')
        state('heard', '', 'x')
        local function hear(self, what, player)
            assert(user(self) == player)
            set(self, 'heard', `{get(self, 'heard')}{what}{player_place(player).x} `)
        end
        function touched(self, player) hear(self, 't', player) end
        function stepped_on(self, player) hear(self, `{#riders(self)}s`, player) end
        function activated(self) hide(self) end";
    let mut world = world(&[("block.luau", script)]);
    let map = b"isotope-map 1\nspawn at 5 5 0\nbox min -9 -9 -1 max 9 9 0 texture a\nentity block name block\nbox min 0 0 0 max 1 1 1 texture a entity block";
    let map = map_text::parse(map).unwrap();
    game_server::create_entities(&mut world, &map);
    let physics = (physics_classic::BACKEND.create)(&map);
    world.set_physics(std::rc::Rc::new(std::cell::RefCell::new(physics)));
    let id = world.find("block").next().unwrap();
    let mut heard = |players: &[(u64, [f32; 3])], hide: bool| {
        world.set(id, "heard", "").unwrap();
        if hide {
            world.activate(id).unwrap();
        }
        for _ in 0..4 {
            let stand = |(number, at): &(u64, [f32; 3])| {
                let mut player = player(*number, *at);
                player.state.on_ground = true;
                player
            };
            world.set_players(players.iter().map(stand).collect());
            world.step();
        }
        world.get::<String>(id, "heard").unwrap()
    };
    // Beside it, but too far away, then close, and still there.
    let (far, beside) = ([-0.5, 0.5, 0.0], [-0.42, 0.5, 0.0]);
    let (left, right) = ([0.25, 0.5, 1.0], [0.75, 0.5, 1.0]);
    assert_eq!(heard(&[(1, far)], false), "");
    assert_eq!(heard(&[(1, beside)], false), "t-0.41999998688697815 ");
    assert_eq!(heard(&[(1, beside)], false), "");
    // Two at once, of whom one was near already.
    assert_eq!(
        heard(&[(1, left), (2, right)], false),
        "t0.75 2s0.25 2s0.75 "
    );
    assert_eq!(heard(&[(1, right), (2, far)], false), "");
    assert_eq!(heard(&[(1, right), (2, left)], false), "t0.25 2s0.25 ");
    assert_eq!(heard(&[], false), "");
    // Nobody touches what is hidden.
    assert_eq!(heard(&[(1, left)], true), "");
}

#[test]
fn a_script_hears_when_another_changes_its_properties() {
    let script = "entity_type('lantern', 'x')
        property('on', false, 'x')
        state('count', 0, 'x')
        function changed(self) set(self, 'count', get(self, 'count') + 1) set(self, 'on', true) end";
    let other = at_every_tick("set(find('lamp'), 'on', false)");
    let mut world = world(&[("lamp.luau", script), ("test.luau", &other)]);
    let lamp = world.create("lantern").unwrap();
    world.set_name(lamp, "lamp").unwrap();
    (0..5).for_each(|_| world.step());
    assert_eq!(world.get::<f64>(lamp, "count").unwrap(), 0.0);
    world.create("test").unwrap();
    // The first time, nothing is different.
    world.set(lamp, "on", true).unwrap();
    (0..5).for_each(|_| world.step());
    assert_eq!(world.get::<f64>(lamp, "count").unwrap(), 4.0);
}

#[test]
fn a_script_hears_that_it_was_blocked_and_released_even_if_it_was_resting() {
    let script = "entity_type('press', 'x')
        state('heard', '', 'x')
        function blocked(self) set(self, 'heard', get(self, 'heard') .. 'b') end
        function used(self) set(self, 'heard', get(self, 'heard') .. 'u') end
        function released(self) set(self, 'heard', get(self, 'heard') .. 'r') end";
    // There is never time, and later there is.
    let none = Times {
        step: Duration::ZERO,
        call: LONG,
    };
    for (times, expected) in [(NO_HURRY, "bur"), (none, "")] {
        let mut world = world_with(&[("press.luau", script)], times);
        let bounds = physics_api::Bounds {
            min: Vec3::ZERO,
            max: Vec3::ONE,
        };
        world.create_from_map(&[MapEntity {
            type_name: "press",
            properties: vec![("name", "press")],
            body: Some(world::Body::new(0, bounds)),
        }]);
        let id = world.find("press").next().unwrap();
        let first = PlayerId::from_bits(1);
        world.press(id, first).unwrap();
        world.release(id).unwrap();
        world.body_mut(id).unwrap().blocked = true;
        world.step();
        world.body_mut(id).unwrap().blocked = false;
        (0..3).for_each(|_| world.step());
        assert_eq!(world.get::<&str>(id, "heard").unwrap(), expected);
        // What nobody asked for is still there.
        assert_eq!(world.take_blocked(id).unwrap(), expected.is_empty());
    }
}

#[test]
fn scripts_cannot_flood_players_with_sounds_or_speed() {
    let code = "for i = 1, 100 do
            play_sound('a', vector.zero)
            push(players()[1], vector.create(3e38, 0, -3e38))
        end
        for i = 1, 1000 do create('test', 'many') end
        set(self, 'number', #find_all('many'))";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let id = world.create("test").unwrap();
    for _ in 0..3 {
        world.set_players(vec![player(1, [0.0; 3])]);
        world.step();
        assert!(world.sounds().len() <= world::MAX_SOUNDS);
        assert!(world.players()[0].push.abs().max_element() <= 1000.0);
    }
    // Several thousand have the name by now.
    assert_eq!(world.get::<f64>(id, "number").unwrap(), 1000.0);
    world.set_players(Vec::new());
    world.step();
    assert_eq!(world.sounds().len(), world::MAX_SOUNDS);
}

/// Everyone stands on the first mover, and it takes a while to find that out.
struct SlowPhysics {
    time: Duration,
    asked: Rc<Cell<usize>>,
}

impl Physics for SlowPhysics {
    fn move_player(&self, _: &mut PlayerState, _: &Command, _: &[Bounds], _: f32) -> Touched {
        unimplemented!()
    }

    fn move_movers(&mut self, _: &[(usize, Pose)], _: &mut [&mut PlayerState]) -> bool {
        unimplemented!()
    }

    fn place_mover(&mut self, _: usize, _: Pose) {}

    fn set_before(&mut self, _: usize, _: Pose, _: f32) {}
    fn set_strengths(&mut self, _: &[f32]) {}

    fn stands_on(&self, _: &PlayerState, _: &Bounds) -> bool {
        false
    }

    fn carry(&self, _: &Bounds, _: Vec3, _: &mut [&mut PlayerState]) {}

    fn sweep_mover(&self, _: usize, _: Pose, _: Vec3, _: Option<usize>) -> Option<Contact> {
        unimplemented!()
    }

    fn sunk_into(&self, _: usize, _: Pose, _: f32) -> Option<(usize, f32)> {
        unimplemented!()
    }

    fn is_in_mover(&self, _: usize, _: usize) -> bool {
        unimplemented!()
    }

    fn water(&self, _: Vec3) -> Option<WaterHere> {
        unimplemented!()
    }

    fn force(&self, _: &Bounds, _: Option<usize>) -> map_api::Force {
        map_api::Force::default()
    }

    fn ridden(&self, _: &PlayerState) -> Option<usize> {
        self.asked.set(self.asked.get() + 1);
        std::thread::sleep(self.time);
        Some(0)
    }

    fn wet(&self, _: &PlayerState) -> Option<Wet> {
        None
    }

    fn sweep(&self, _: Vec3, _: Vec3, _: Vec3) -> Option<Contact> {
        None
    }

    fn looked_at(&self, _: Vec3, _: Vec3) -> Option<usize> {
        None
    }

    fn check_start(&self, _: Vec3) -> Result<(), BadStart> {
        Ok(())
    }

    fn trace(&self, _: Vec3, _: Vec3) -> Option<Contact> {
        None
    }
}

/// Two blocks in the same place, and two players on them. Also how often the
/// physics was asked what someone stands on.
fn blocks_with_riders(times: Times, slow: Duration) -> (World, Rc<Cell<usize>>) {
    let script = "entity_type('block', 'x')
        needs_shapes()
        state('steps', 0, 'x')
        state('riders', 0, 'x')
        function activated(self) set(self, 'steps', get(self, 'steps') + 1) end
        function stepped_on(self, player)
            -- Not in the test of time, where this would count as time of the call.
            if get(self, 'steps') == 0 then set(self, 'riders', #riders(self)) end
        end";
    let mut world = world_with(&[("block.luau", script)], times);
    let map = b"isotope-map 1\nspawn at 5 5 0\nbox min -9 -9 -1 max 9 9 0 texture a\nentity block name a\nbox min 0 0 0 max 1 1 1 texture a entity a\nentity block name b\nbox min 0 0 0 max 1 1 1 texture a entity b";
    game_server::create_entities(&mut world, &map_text::parse(map).unwrap());
    let asked = Rc::new(Cell::new(0));
    let physics = SlowPhysics {
        time: slow,
        asked: asked.clone(),
    };
    world.set_physics(Rc::new(RefCell::new(Box::new(physics))));
    let place = [0.5, 0.5, 1.0];
    world.set_players(vec![player(1, place), player(2, place)]);
    (world, asked)
}

#[test]
fn what_a_player_stands_on_is_found_out_once_in_a_step() {
    let (mut world, asked) = blocks_with_riders(NO_HURRY, Duration::ZERO);
    let [a, b] = ["a", "b"].map(|name| world.find(name).next().unwrap());
    for step in 1..4 {
        world.step();
        assert_eq!(asked.get(), 2 * step);
    }
    assert_eq!(world.get::<f64>(a, "riders").unwrap(), 2.0);
    assert_eq!(world.get::<f64>(b, "riders").unwrap(), 0.0);
    // Between steps things move, so nothing is remembered.
    world.riders(a);
    world.riders(a);
    assert_eq!(asked.get(), 10);
}

#[test]
fn to_find_out_what_happened_counts_as_time_of_the_scripts() {
    let step = Duration::from_millis(50);
    let times = Times { step, call: LONG };
    let (mut world, _) = blocks_with_riders(times, step);
    let [a, b] = ["a", "b"].map(|name| world.find(name).next().unwrap());
    for id in [a, b] {
        world.activate(id).unwrap();
    }
    world.step();
    assert_eq!(world.get::<f64>(b, "steps").unwrap(), 0.0);
    // It goes first now.
    world.step();
    assert_eq!(world.get::<f64>(b, "steps").unwrap(), 1.0);
}

#[test]
fn what_breaks_again_and_again_in_a_step_is_listed_once() {
    let script = "entity_type('pane', 'x')
        needs_shapes()
        function tick(self)
            for _ = 1, 100 do shatter(self, true) show(self) end
            shatter(self)
        end";
    let mut world = world(&[("pane.luau", script)]);
    let map = b"isotope-map 1\nspawn at 5 5 0\nbox min -9 -9 -1 max 9 9 0 texture a\nentity pane name pane\nbox min 0 0 0 max 1 1 1 texture a entity pane";
    game_server::create_entities(&mut world, &map_text::parse(map).unwrap());
    let pane = world.find("pane").next().unwrap();
    world.step();
    assert!(world.broken().contains(&pane));
    assert_eq!(world.broken().len(), 1);
}

#[test]
fn activate_links_works_after_shatter() {
    let pane = "entity_type('pane', 'Breaks')
        needs_shapes()
        links('target', 'What breaking it starts')
        function activated(self)
            shatter(self)
            activate_links(self, 'target')
        end";
    let bell = "entity_type('bell', 'Counts')
        state('rings', 0, 'How often')
        function activated(self)
            set(self, 'rings', get(self, 'rings') + 1)
        end";
    let mut world = world(&[("pane.luau", pane), ("bell.luau", bell)]);
    let map = b"isotope-map 1
spawn at 5 5 0
box min -9 -9 -1 max 9 9 0 texture a
entity pane name pane target bell
box min 0 0 0 max 1 1 1 texture a entity pane
entity bell name bell";
    game_server::create_entities(&mut world, &map_text::parse(map).unwrap());
    let pane = world.find("pane").next().unwrap();
    let bell = world.find("bell").next().unwrap();
    world.activate(pane).unwrap();
    world.step();

    assert!(!world.contains(pane));
    assert!(world.broken().contains(&pane));
    assert!(world.happened().failed.is_empty());
    assert_eq!(world.get(bell, "rings"), Ok(1.0));
}

#[test]
fn a_script_hears_of_what_it_launched() {
    let script = "entity_type('thrower', 'x')
        state('heard', '', 'x')
        state('flight', -1, 'x')
        local function hear(self, text) set(self, 'heard', get(self, 'heard') .. text) end
        function activated(self)
            local function throw(way, seconds)
                return launch('ball', vector.create(0, 0, 1), way, seconds, false, false, nil, self)
            end
            local first = throw(vector.create(60, 0, 0))
            local second = throw(vector.create(-60, 0, 0), 0.05)
            hear(self, `{second - first} `)
            set(self, 'flight', first)
        end
        function flight_hit(self, flight, place, entity, player)
            hear(self, `hit {flight == get(self, 'flight')} {place.x > 1.5} {entity} {player_place(player).x} `)
        end
        function flight_ended(self, flight, place)
            hear(self, `end {flight - get(self, 'flight')} {place.x < 0} `)
        end
        function player_hit(self) hear(self, 'wrong') end";
    let mut world = world(&[("thrower.luau", script)]);
    let id = world.create("thrower").unwrap();
    world.set_players(vec![player(1, [2.0, 0.0, 0.0])]);
    world.activate(id).unwrap();
    for _ in 0..10 {
        world.step();
    }
    let heard = world.get::<String>(id, "heard").unwrap();
    assert_eq!(heard, "1 hit true true nil 2 end 0 false end 1 true ");
    assert_eq!(world.players()[0].push, Vec3::ZERO);
}

#[test]
fn wrong_flights_bursts_and_places_are_mistakes() {
    for (code, why) in [
        (
            "launch('a b', vector.zero, vector.zero)",
            "needs small letters",
        ),
        (
            "launch('a', vector.zero, vector.create(201, 0, 0))",
            "at most 200 metres a second",
        ),
        ("launch('a', vector.zero, vector.zero, -1)", "negative"),
        (
            "local gate = find('gate') remove(gate) launch('a', vector.zero, vector.zero, 1, true, true, nil, gate)",
            "no longer exists",
        ),
        ("reach(vector.zero, 51)", "to 50 metres"),
        ("reach(vector.zero, 0)", "to 50 metres"),
        ("reach('here', 5)", "`place` must be: vector or entity"),
        ("burst(vector.zero, 51)", "to 50 metres"),
        ("burst(vector.zero, 1, {})", "1 to 3 colors"),
        (
            "burst(vector.zero, 1, { vector.create(0, 0, 256) })",
            "from 0 to 255",
        ),
        (
            "local c = vector.zero burst(c, 1, { c, c, c, c })",
            "3 colors at most",
        ),
    ] {
        let mistake = mistake(code);
        assert!(mistake.contains(why), "{code}: {mistake}");
    }
}

#[test]
fn wrong_lights_are_mistakes() {
    for (code, why) in [
        ("set_light('hall', 5)", "player, entity or the number"),
        ("set_light(vector.zero, 5)", "player, entity or the number"),
        ("set_light(self, 5)", "no shapes"),
        ("set_light(1.5, 5)", "no flight has this number"),
        ("set_light(-1, 5)", "no flight has this number"),
        ("set_light(0 / 0, 5)", ""),
        ("set_light(7, 5)", "is gone"),
        ("flash_light(true, 1, 5)", "or a vector"),
        ("flash_light(vector.zero, 11, 5)", "to 10 seconds"),
        ("flash_light(vector.zero, 1, 51)", "to 50 metres"),
        ("flash_light(vector.zero, 1, 5, nil, 0)", "to 100"),
        (
            "flash_light(vector.zero, 1, 5, vector.create(0, 0, 256))",
            "from 0 to 255",
        ),
        (
            "flash_light(vector.zero, 1, 5, nil, 1, vector.create(0, 0, 101))",
            "at most 100 metres",
        ),
        (
            "set_light(1, 5, nil, nil, nil, vector.create(0, 0, 1))",
            "needs an `angle`",
        ),
        ("set_light(1, 5, nil, nil, 171)", "to 170 degrees"),
        ("set_light(1, 5, nil, nil, 9, vector.zero)", "nowhere"),
        ("take_light('hall')", "player, entity or the number"),
    ] {
        let mistake = mistake(code);
        assert!(!mistake.is_empty(), "{code}");
        assert!(mistake.contains(why), "{code}: {mistake}");
    }
    assert_eq!(mistake("take_light(self) take_light(7)"), "");
}

#[test]
fn a_script_gives_lights_to_what_flies_and_moves() {
    let code = "if time() == 0 then
            local flight = launch('ball', vector.zero, vector.create(0, 0, 9))
            set_light(flight, 5)
            flash_light(flight, 1, 5)
            set_light(find('car'), 3, nil, nil, 40, vector.create(0, 2, 0))
            set_light(find('car'), 4, nil, nil, 40, vector.create(0, 2, 0))
        end";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let map = "isotope-map 1\nspawn at 0 0 0\nentity door name car\nentity test
        box min 0 0 0 max 1 1 1 texture a entity car";
    let map = map_text::parse(map.as_bytes()).unwrap();
    assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
    world.step();
    let car = world.find("car").next().unwrap();
    let beam = Light::new([255; 3], 1.0, 4.0).unwrap();
    let beam = beam.spot(40.0, Vec3::Y).unwrap();
    let shining = world.light_of(Owner::Entity(car)).unwrap();
    assert_eq!(
        (shining.carrier, shining.light),
        (Carrier::Entity(car), beam)
    );
    let flights = world.lights();
    let flights = flights.filter(|shining| matches!(shining.carrier, Carrier::Flight(_)));
    assert_eq!(flights.count(), 2);
}

#[test]
fn wrong_sounds_that_go_on_are_mistakes() {
    for (code, why) in [
        ("set_sound('hall', 'hum')", "player, entity or the number"),
        ("set_sound(self, 'hum')", "no shapes"),
        ("set_sound(7, 'hum')", "is gone"),
        ("set_sound(1, '../hum')", "small letters"),
        ("set_sound(1, 'hum', 1001)", "to 1000 metres"),
        ("set_sound(1, 'hum', 5, 1.5)", "volume is from 0 to 1"),
        ("set_sound(1, 'hum', 5, 1, 61)", "to 60 seconds"),
        ("take_sound('hall')", "player, entity or the number"),
    ] {
        let mistake = mistake(code);
        assert!(mistake.contains(why), "{code}: {mistake}");
    }
    assert_eq!(mistake("take_sound(self) take_sound(7)"), "");
}

#[test]
fn a_script_gives_sounds_to_what_flies_and_to_players() {
    let code = "if time() == 0 then
            set_sound(launch('ball', vector.one * 5, vector.create(0, 0, 9)), 'whistle')
            set_sound(players()[1], 'hum', 5)
        end";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    world.create("test").unwrap();
    let someone = player(1, [0.0; 3]);
    world.set_players(vec![someone]);
    world.step();
    assert!(world.happened().failed.is_empty());
    let own = world.ongoing_of(Owner::Player(someone.id)).unwrap();
    assert_eq!(own.carrier, Carrier::Player(someone.id));
    assert_eq!(own.sound, OngoingSound::new("hum", 5.0, 1.0, 0.5).unwrap());
    let mut others = world.ongoing().filter(|sounding| *sounding != own);
    let other = others.next().unwrap();
    assert!(matches!(other.carrier, Carrier::Flight(_)));
    let whistle = OngoingSound::new("whistle", 22.0, 1.0, 0.5).unwrap();
    assert_eq!(other.sound, whistle);
}

/// The example in `docs/scripts.md`.
#[test]
fn a_key_switches_the_light_of_a_player() {
    let text = include_str!("../../../docs/scripts.md").replace('\r', "");
    let mut blocks = text.split("```luau\n").skip(1);
    let block = blocks.find(|block| block.contains("\"player_lights\""));
    let script = block.unwrap().split("```").next().unwrap();
    let mut world = world(&[("lights.luau", script)]);
    world.create("player_lights").unwrap();
    world.set_actions(vec!["light".into()]);
    let mut someone = player(1, [0.0; 3]);
    for (pressed, is_lit) in [(0, false), (1, true), (0, true), (1, false), (1, true)] {
        someone.actions.pressed = pressed;
        world.set_players(vec![someone]);
        world.step();
        let light = world.light_of(Owner::Player(someone.id));
        assert_eq!(light.is_some(), is_lit);
    }
    world.set_players(Vec::new());
    world.step();
    assert_eq!(world.lights().count(), 0);
    assert!(world.happened().failed.is_empty());
}

/// Defines a type that writes down what it is told.
fn listener(name: &str, more: &str) -> String {
    format!(
        "entity_type('{name}', 'Listens')
        state('heard', '', 'What it was told')
        function told(self, message, ...)
            local values = {{}}
            for i = 1, select('#', ...) do
                values[i] = tostring((select(i, ...)))
            end
            set(self, 'heard', `{{get(self, 'heard')}}{{message}}({{table.concat(values, ' ')}}) `)
            {more}
        end"
    )
}

#[test]
fn every_script_is_told_each_message_once_in_order() {
    let teller = "entity_type('teller', 'Tells')
        function activated(self)
            tell('all', 1.5, 'text', false, nil, vector.create(1, 2, 3), self, players()[1])
            tell('none')
        end";
    let kinds = listener(
        "early",
        "if message == 'all' then
            local number, text, no, nothing, place, entity, player = ...
            assert(number == 1.5 and text == 'text' and no == false and nothing == nil)
            assert(place == vector.create(1, 2, 3))
            assert(name(entity) == 'me' and player_place(player).x == 4)
            set(self, 'heard', get(self, 'heard') .. 'right ')
        end",
    );
    let late = listener("late", "").replace("tostring((select(i, ...)))", "typeof(select(i, ...))");
    let mut world = world(&[
        ("early.luau", &kinds),
        ("teller.luau", teller),
        ("late.luau", &late),
    ]);
    world.set_players(vec![player(1, [4.0, 0.0, 0.0])]);
    let [early, teller, late] = ["early", "teller", "late"].map(|name| world.create(name).unwrap());
    world.set_name(teller, "me").unwrap();
    let heard = |world: &World, id| world.get::<String>(id, "heard").unwrap();
    world.activate(teller).unwrap();
    world.step();
    // It had its turn before the one who tells.
    assert_eq!(heard(&world, early), "");
    let after = heard(&world, late);
    assert_eq!(after.matches(") ").count(), 2, "{after}");
    assert!(after.starts_with("all(number string boolean nil vector "));
    assert!(after.ends_with(") none() "), "{after}");
    // What is no script can tell something too.
    let values = vec![
        Detail::Player(PlayerId::from_bits(1)),
        Detail::Value(8.0.into()),
    ];
    world.tell(Message::new("shot", values).unwrap());
    let too_late = world.create("early").unwrap();
    for _ in 0..3 {
        world.step();
    }
    let early = heard(&world, early);
    assert!(early.contains("right none() shot("), "{early}");
    assert_eq!(early.matches(") ").count(), 3, "{early}");
    assert_eq!(heard(&world, late).matches(") ").count(), 3);
    assert_eq!(heard(&world, too_late), "");
}

/// Each answer to itself waits for the next step, however much time there is.
#[test]
fn a_script_that_answers_itself_does_not_stop_the_world() {
    let script = "entity_type('echo', 'x')
        state('told', 0, 'x')
        state('struck', 0, 'x')
        local function count(self, what) set(self, what, get(self, what) + 1) end
        function started(self) tell('again') strike(self, 1) end
        function told(self) count(self, 'told') tell('again') end
        function struck(self) count(self, 'struck') strike(self, 1) end";
    let mut world = world(&[("echo.luau", script)]);
    let id = world.create("echo").unwrap();
    for _ in 0..5 {
        world.step();
    }
    let counts = ["told", "struck"].map(|what| world.get::<f64>(id, what).unwrap());
    assert_eq!(counts, [5.0; 2]);
}

/// When too much flies, the oldest makes room, which its owner hears of.
#[test]
fn a_script_that_launches_when_a_flight_ends_does_not_stop_the_world() {
    let script = "entity_type('juggler', 'x')
        state('ended', 0, 'x')
        local function throw(self)
            launch('ball', vector.zero, vector.zero, nil, false, false, nil, self)
        end
        function started(self) for i = 1, 65 do throw(self) end end
        function flight_ended(self)
            set(self, 'ended', get(self, 'ended') + 1)
            throw(self)
        end";
    let mut world = world(&[("juggler.luau", script)]);
    let id = world.create("juggler").unwrap();
    for _ in 0..5 {
        world.step();
    }
    assert_eq!(world.get(id, "ended"), Ok(5.0));
}

#[test]
fn a_script_strikes_things_and_hears_who_struck_it() {
    let script = "entity_type('anvil', 'x')
        state('heard', '', 'x')
        function activated(self)
            local player = players()[1]
            strike(self, 2, nil, player)
            strike(self, 3, nil, player)
            strike(self, 0.5)
            strike(find('tough'), 5)
            strike(find('weak'), 0)
            strike(find('glass'), 1, vector.create(0, 0, 3))
        end
        function struck(self, player, strength)
            local who = if player then player_place(player).x else 'nobody'
            assert(user(self) == player or not player)
            set(self, 'heard', `{get(self, 'heard')}{who} {strength} `)
        end";
    let mut world = world(&[("anvil.luau", script)]);
    let map = "isotope-map 1
        spawn at 0 0 0
        entity anvil name anvil
        entity breakable name tough struck false
        box min 0 0 0 max 1 1 1 texture a entity tough
        entity breakable name weak
        box min 4 0 0 max 5 1 1 texture a entity weak
        entity breakable name glass
        box min 6 0 0 max 7 1 1 texture a entity glass";
    game_server::create_entities(&mut world, &map_text::parse(map.as_bytes()).unwrap());
    world.set_players(vec![player(1, [4.0, 0.0, 0.0])]);
    let anvil = world.find("anvil").next().unwrap();
    world.activate(anvil).unwrap();
    for _ in 0..2 {
        world.step();
    }
    let heard = world.get::<String>(anvil, "heard").unwrap();
    assert_eq!(heard, "4 5 nobody 0.5 ");
    let left = ["tough", "weak", "glass"].map(|name| world.find(name).count());
    assert_eq!(left, [1, 1, 0]);
}

#[test]
fn a_script_plays_the_sound_of_what_it_hits() {
    let code = "local from = vector.create(0, 0, 1)
        local down, _, _, _, floor = trace(from, vector.create(0, 0, -5))
        play_sound('hit', down, nil, floor)
        local wall, _, _, other, _, steel =
            player_trace(players()[1], vector.create(0, 1, 0), 9)
        play_sound('hit', wall, 30, steel)
        local _, _, _, me, none = trace(vector.create(0, -3, 1), vector.create(0, 3, 1))
        local _, _, _, _, nowhere = trace(from, vector.create(5, 0, 1))
        set(self, 'result', `{floor} {steel} {me ~= nil} {none} {nowhere}`)";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let map = b"isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture Floor_1\nbox min -9 2 0 max 9 3 4 texture steel";
    let map = map_text::parse(map).unwrap();
    game_server::create_entities(&mut world, &map);
    let physics = (physics_classic::BACKEND.create)(&map);
    world.set_physics(Rc::new(RefCell::new(physics)));
    world.set_players(vec![player(1, [0.0; 3])]);
    let id = world.create("test").unwrap();
    world.step();
    assert_eq!(world.get(id, "result"), Ok("Floor_1 steel true nil nil"));
    let sounds = world.sounds().iter();
    let sounds: Vec<_> = sounds.map(|s| (s.range(), s.material())).collect();
    assert_eq!(sounds, [(22.0, Some("Floor_1")), (30.0, Some("steel"))]);
}

/// Sees the second player halfway, wherever anyone looks.
struct Halfway;

impl Sight for Halfway {
    fn trace(&self, _: &World, player: PlayerId, from: Vec3, by: Vec3) -> Option<Sighted> {
        assert_eq!((player.to_bits(), from.x), (1, 1.0));
        assert_eq!(by, Vec3::X * 8.0);
        Some(Sighted {
            player: PlayerId::from_bits(2),
            part: "head",
            share: 0.5,
        })
    }
}

#[test]
fn a_script_finds_whom_a_player_aims_at() {
    let code = "local me = players(vector.create(1, 0, 0))[1]
        local place, surface, entity, other, part, material = player_trace(me, vector.create(5, 0, 0), 8)
        set(self, 'result', if place
            then `{place.x} {surface.x} {entity} {player_place(other).x} {part} {material}`
            else 'nothing')";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    // Where the second one is does not matter, only where they were seen.
    world.set_players(vec![player(1, [1.0, 0.0, 0.0]), player(2, [3.0, 0.0, 0.0])]);
    let id = world.create("test").unwrap();
    world.set_sight(Some(Box::new(Halfway)));
    world.step();
    assert_eq!(world.get(id, "result"), Ok("5 -1 nil 3 head nil"));
    world.set_sight(None);
    world.step();
    assert_eq!(world.get(id, "result"), Ok("nothing"));

    let mistake = |code: &str| {
        let code = format!(
            "local _, why = pcall(player_trace, {code}) set(self, 'result', tostring(why))"
        );
        let mut world = self::world(&[("test.luau", &at_every_tick(&code))]);
        world.set_players(vec![player(1, [0.0; 3])]);
        let id = world.create("test").unwrap();
        world.step();
        world.get::<String>(id, "result").unwrap()
    };
    for (code, expected) in [
        ("players()[1], vector.zero, 1", "points nowhere"),
        ("players()[1], vector.one, 0", "more than 0"),
        ("players()[1], vector.one, 1001", "up to 1000"),
    ] {
        let found = mistake(code);
        assert!(found.contains(expected), "{code}: {found}");
    }
}

/// Runs this code in the first step of something that is 2 m long and 10 m after the start
/// of the path `rails`: 20 m ahead, a bend to the left with a radius of 5 m, and 20 m more.
fn on_rails(code: &str) -> World {
    let points = [(0.0, 0.0), (25.0, 0.0), (25.0, 25.0)].map(|(x, y)| paths::Point {
        place: Vec3::new(x, y, 0.0),
        radius: Some(5.0),
    });
    on_path(paths::Path::new(&points, false).unwrap(), code)
}

/// The same on a square of 40 m with such bends, which is closed.
fn on_ring(code: &str) -> World {
    let points = [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)].map(|(x, y)| paths::Point {
        place: Vec3::new(x, y, 0.0),
        radius: Some(5.0),
    });
    on_path(paths::Path::new(&points, true).unwrap(), code)
}

fn on_path(rails: paths::Path, code: &str) -> World {
    let script = format!(
        "entity_type('test', '') state('result', '', '') state('count', 0, '')
        state('number', 0, '')
        function started(self) {code} end
        function arrived(self) set(self, 'count', get(self, 'count') + 1) end"
    );
    let mut world = world(&[("test.luau", &script)]);
    world.set_paths([("rails".to_string(), rails)].into_iter().collect());
    let bounds = Bounds {
        min: Vec3::new(9.0, -1.0, 0.0),
        max: Vec3::new(11.0, 1.0, 2.0),
    };
    world.create_from_map(&[MapEntity {
        type_name: "test",
        properties: vec![("name", "it")],
        body: Some(world::Body::new(0, bounds)),
    }]);
    world.step();
    world
}

#[test]
fn scripts_know_the_paths_of_the_map() {
    let result = |code: &str| -> String {
        let world = on_rails(&format!("set(self, 'result', {code})"));
        world
            .get(world.find("it").next().unwrap(), "result")
            .unwrap()
    };
    let checks = [
        ("string.format('%.3f', path_length('rails'))", "47.854"),
        ("tostring(path_place('rails', 4))", "4, 0, 0"),
        ("tostring(select(2, path_place('rails', 99)))", "0, 1, 0"),
        (
            "tostring(path_nearest('rails', vector.create(7, 3, 1)))",
            "7",
        ),
        ("tostring(path_distance(self, 'rails'))", "10"),
        (
            "select(2, pcall(path_length, 'road'))",
            "the map has no path \"road\"",
        ),
    ];
    for (code, expected) in checks {
        let found = result(code);
        assert!(found.contains(expected), "{code}: {found}");
    }
}

#[test]
fn a_script_lets_anything_follow_a_path() {
    let mut world = on_rails("follow_path(self, 'rails', 5, nil, 2, 0.5)");
    let id = world.find("it").next().unwrap();
    let run = |world: &mut World, steps: u32| (0..steps).for_each(|_| world.step());
    let distance = |world: &World| world.distance_on(id, 0).unwrap();
    run(&mut world, 49);
    assert_eq!(distance(&world), 10.0);
    // 6.25 m to speed up and as many to slow down, in 5 s, and 25.354 m in between.
    run(&mut world, 1006);
    assert!(distance(&world) < 47.854);
    run(&mut world, 3);
    assert!((distance(&world) - 47.854).abs() < 1e-3);
    let pose = world.pose(id).unwrap();
    assert!((pose.yaw() - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
    let middle = pose.apply(Vec3::new(10.0, 0.0, 0.0));
    assert!(
        middle.distance(Vec3::new(25.0, 25.0, 0.0)) < 1e-3,
        "{middle}"
    );
    assert_eq!(world.get::<f64>(id, "count"), Ok(1.0));
}

#[test]
fn a_script_puts_a_wagon_on_and_takes_it_off() {
    // It goes back to the start of the path, where the wagon stands in between.
    let script = "set_timer(self, 1)
        end
        function timer(self)
            local wagon = find('wagon')
            if get(wagon, 'leader') then
                set(wagon, 'leader', nil)
            else
                set(wagon, 'leader', self)
                set_timer(self, 20)
            end
            follow_path(self, 'rails', 5, 0)";
    let mut world = on_rails(script);
    let bounds = Bounds {
        min: Vec3::new(3.0, -1.0, 0.0),
        max: Vec3::new(5.0, 1.0, 2.0),
    };
    world.create_from_map(&[MapEntity {
        type_name: "follower",
        properties: vec![("name", "wagon")],
        body: Some(world::Body::new(1, bounds)),
    }]);
    let distances = |world: &World| {
        let find = |name| world.find(name).next().unwrap();
        ["it", "wagon"].map(|name| world.distance_on(find(name), 0).unwrap())
    };
    (0..1500).for_each(|_| world.step());
    let [it, wagon] = distances(&world);
    assert!(
        (it - 6.0).abs() < 1e-3 && wagon.abs() < 1e-3,
        "{it} {wagon}"
    );
    (0..1500).for_each(|_| world.step());
    let [it, wagon] = distances(&world);
    assert!(it.abs() < 1e-3 && wagon.abs() < 1e-3, "{it} {wagon}");
    // Once for each time that it stopped.
    let it = world.find("it").next().unwrap();
    assert_eq!(world.get::<f64>(it, "count"), Ok(2.0));
}

#[test]
fn a_script_changes_its_mind_on_the_way_without_a_jerk() {
    let script = "follow_path(self, 'rails', 5, 40, 2, 0, 'sides', 1)
        set_timer(self, 2)
        end
        function timer(self)
            set(self, 'result', `{path_distance(self, 'rails')}`)
            follow_path(self, 'rails', 5, 30, 2, 0, 'sides', 1)";
    let mut world = on_rails(script);
    let id = world.find("it").next().unwrap();
    let motion = |world: &World| world.body(id).unwrap().motion;
    let first = motion(&world);
    let (mut last, mut speed) = (world.distance_on(id, 0).unwrap(), 0.0);
    for _ in 0..900 {
        world.step();
        let now = world.distance_on(id, 0).unwrap();
        // 2 m/s more each second, in steps of 10 ms.
        assert!((now - last - speed).abs() < 3.1e-4, "{now}");
        (last, speed) = (now, now - last);
    }
    assert!((last - 30.0).abs() < 1e-6, "{last}");
    let result: String = world.get(id, "result").unwrap();
    assert!(result.parse::<f64>().unwrap() > 13.9, "{result}");
    assert!(motion(&world) != first && motion(&world).time().unwrap().0 == first.time().unwrap().0);
}

#[test]
fn a_script_leads_something_on_along_another_path() {
    let script = "follow_path(self, 'rails', 5, nil, 2)
        set_timer(self, 2.5)
        end
        function timer(self)
            local shared, far = path_shared(self, 'branch'), path_shared(self, 'far')
            set(self, 'result', `{shared} {far} {path_shared(self, 'rails')}`)
            follow_path(self, 'branch', 5, nil, 2)
            -- Once more in the same step changes nothing.
            follow_path(self, 'branch', 5, nil, 2)";
    let mut world = on_rails(script);
    let straight = |from, to| {
        let points = [from, to].map(|place| paths::Point {
            place,
            radius: None,
        });
        paths::Path::new(&points, false).unwrap()
    };
    let rails = world.paths().get(0).unwrap().clone();
    let branch = straight(Vec3::X * 5.0, Vec3::X * 60.0);
    let far = straight(Vec3::Y * 9.0, Vec3::new(50.0, 9.0, 0.0));
    let all = [("rails", rails), ("branch", branch), ("far", far)];
    world.set_paths(
        all.map(|(name, path)| (name.to_string(), path))
            .into_iter()
            .collect(),
    );
    let id = world.find("it").next().unwrap();
    let place = |world: &World| world.pose(id).unwrap().place().x;
    let (mut last, mut speed) = (place(&world), 0.0);
    for _ in 0..1600 {
        world.step();
        let now = place(&world);
        assert!((now - last - speed).abs() < 3.1e-4, "{now}");
        (last, speed) = (now, now - last);
    }
    // To the end of the other path, 50 m from where it began.
    assert!((last - 50.0).abs() < 1e-3, "{last}");
    assert_eq!(world.get::<f64>(id, "count"), Ok(1.0));
    let result: String = world.get(id, "result").unwrap();
    let words: Vec<&str> = result.split(' ').collect();
    let [shared, "nil", rails] = words[..] else {
        panic!("{result}")
    };
    let [shared, rails] = [shared, rails].map(|number| number.parse::<f64>().unwrap());
    assert!(
        rails > 15.0 && (rails - shared - 5.0).abs() < 1e-3,
        "{result}"
    );
}

#[test]
fn a_script_knows_which_paths_are_closed() {
    let code = "set(self, 'result', `{path_closed('rails')} {pcall(path_closed, 'road')}`)";
    for (world, expected) in [
        (on_rails(code), "false false"),
        (on_ring(code), "true false"),
    ] {
        let id = world.find("it").next().unwrap();
        assert_eq!(world.get::<String>(id, "result").unwrap(), expected);
    }
}

#[test]
fn something_goes_round_and_round_both_ways_until_a_script_says_where_to_stop() {
    let script = "follow_path(self, 'rails', -6, nil, 3)
        set(self, 'result', `{path_speed(self)}`)
        set_timer(self, 30)
        end
        function timer(self)
            if get(self, 'number') == 0 then
                set(self, 'number', 1)
                set(self, 'result', `{path_speed(self)} {path_distance(self, 'rails')}`)
                follow_path(self, 'rails', 6, nil, 3)
                set_timer(self, 10)
            else
                set(self, 'result', `{path_speed(self)}`)
                follow_path(self, 'rails', 6, path_distance(self, 'rails') + 9, 3)
            end";
    let mut world = on_ring(script);
    let id = world.find("it").next().unwrap();
    let result = |world: &World| -> Vec<f64> {
        let result: String = world.get(id, "result").unwrap();
        let numbers = result.split(' ').map(|number| number.parse().unwrap());
        numbers.collect()
    };
    let to = |world: &World| match world.body(id).unwrap().motion.way() {
        physics_api::Way::Follow(follow) => follow.to,
        other => panic!("{other:?}"),
    };
    let distance = |world: &World| world.distance_on(id, 0).unwrap();
    // It stood when it was told to go.
    assert_eq!(result(&world), [0.0]);
    assert_eq!(to(&world), f64::NEG_INFINITY);
    let ring = world.paths().get(0).unwrap().clone();
    let mut last = distance(&world);
    let mut steps = 0;
    loop {
        world.step();
        steps += 1;
        if result(&world).len() == 2 {
            break;
        }
        assert!(steps < 4000);
        let now = distance(&world);
        assert!(now <= last && last - now < 0.0601, "{last} {now}");
        last = now;
        // Always on the path, also after more than a round.
        let seen = world.pose(id).unwrap().apply(Vec3::X * 10.0);
        assert!(seen.distance(ring.at(now).place) < 1e-3, "{seen} at {now}");
    }
    // 6 m back to speed up, and then 6 m in each of 28 seconds: more than the 151 m around.
    // The path begins after its first bend, 5 m before the middle of the entity.
    assert!((2999..=3001).contains(&steps), "{steps}");
    last = distance(&world);
    let [speed, far] = result(&world)[..] else {
        panic!("two numbers")
    };
    assert!((speed + 6.0).abs() < 1e-4, "{speed}");
    assert!((far - (5.0 - 6.0 - 6.0 * 28.0)).abs() < 0.1, "{far}");
    assert_eq!(world.get::<f64>(id, "count"), Ok(0.0));

    // The other way, which never ends either.
    assert_eq!(to(&world), f64::INFINITY);
    while result(&world).len() == 2 {
        world.step();
        let now = distance(&world);
        assert!(now >= last && now - last < 0.0601, "{last} {now}");
        last = now;
    }
    assert!((result(&world)[0] - 6.0).abs() < 1e-4);
    assert_eq!(world.get::<f64>(id, "count"), Ok(0.0));

    // 9 m further it stops, and says so.
    let stop = to(&world);
    assert!(
        stop.is_finite() && (stop - last - 9.0).abs() < 0.1,
        "{stop}"
    );
    (0..400).for_each(|_| world.step());
    assert_eq!(distance(&world), stop);
    assert_eq!(world.get::<f64>(id, "count"), Ok(1.0));
}

#[test]
fn a_negative_speed_leads_back_to_the_start_of_an_open_path() {
    let mut world = on_rails("follow_path(self, 'rails', -5, nil, 2, 0, 'sides', 2)");
    let id = world.find("it").next().unwrap();
    (0..600).for_each(|_| world.step());
    // Where both of its axles are still on the path.
    assert!((world.distance_on(id, 0).unwrap() - 1.0).abs() < 1e-6);
    assert_eq!(world.get::<f64>(id, "count"), Ok(1.0));
    // With a distance, only how fast counts.
    let mut world = on_rails("follow_path(self, 'rails', -5, 20, 2)");
    (0..600).for_each(|_| world.step());
    assert!((world.distance_on(id, 0).unwrap() - 20.0).abs() < 1e-6);
}

#[test]
fn a_script_tells_how_fast_something_is_on_its_path() {
    let script = "follow_path(self, 'rails', 5, 40, 2, 0.5)
        set_timer(self, 0.1)
        end
        function timer(self) set(find('wagon'), 'leader', self) end
        function tick(self)
            set(self, 'result', `{path_speed(self)} {path_speed(find('wagon'))}`)";
    let mut world = on_rails(script);
    let bounds = Bounds {
        min: Vec3::new(3.0, -1.0, 0.0),
        max: Vec3::new(5.0, 1.0, 2.0),
    };
    world.create_from_map(&[MapEntity {
        type_name: "follower",
        properties: vec![("name", "wagon")],
        body: Some(world::Body::new(1, bounds)),
    }]);
    let id = world.find("it").next().unwrap();
    let speeds = |world: &mut World, steps: u32| -> [f64; 2] {
        (0..steps).for_each(|_| world.step());
        let result: String = world.get(id, "result").unwrap();
        let mut speeds = result.split(' ').map(|speed| speed.parse().unwrap());
        [speeds.next().unwrap(), speeds.next().unwrap()]
    };
    let near = |[it, wagon]: [f64; 2], expected: f64| {
        assert!((it - expected).abs() < 0.03, "{it}, not {expected}");
        assert_eq!(it, wagon);
    };
    // It waits for half a second, gains 2 m/s in each second, and brakes as early as needed.
    near(speeds(&mut world, 40), 0.0);
    near(speeds(&mut world, 110), 2.0);
    let mut last = speeds(&mut world, 250)[0];
    near([last; 2], 5.0);
    while last > 0.0 {
        let now = speeds(&mut world, 1);
        assert!(now[0] <= last && last - now[0] < 0.03, "{now:?}");
        last = now[0];
    }
    assert!((world.distance_on(id, 0).unwrap() - 40.0).abs() < 0.03);
    // What follows no path has no speed on one.
    let world = on_rails("move_to(self, vector.one, 3) set(self, 'result', `{path_speed(self)}`)");
    assert_eq!(world.get::<String>(id, "result").unwrap(), "0");
}

#[test]
fn a_script_puts_a_train_with_its_wagon_somewhere_else_on_its_path_at_once() {
    let script = "put_on_path(self, 'rails', path_distance(self, 'rails'))
        set_timer(self, 0.2)
        end
        function timer(self)
            set(self, 'number', get(self, 'number') + 1)
            if get(self, 'number') == 1 then
                set(find('wagon'), 'leader', self)
                set_timer(self, 1)
            elseif get(self, 'number') == 2 then
                put_on_path(self, 'rails', 24, 'sides')
                set(self, 'result', `{path_distance(self, 'rails')} {path_speed(self)}`)
                set_timer(self, 1)
            else
                -- Not further than the wagon has room.
                put_on_path(self, 'rails', -5)
            end";
    let mut world = on_rails(script);
    let bounds = Bounds {
        min: Vec3::new(3.0, -1.0, 0.0),
        max: Vec3::new(5.0, 1.0, 2.0),
    };
    world.create_from_map(&[MapEntity {
        type_name: "follower",
        properties: vec![("name", "wagon")],
        body: Some(world::Body::new(1, bounds)),
    }]);
    let ids = ["it", "wagon"].map(|name| world.find(name).next().unwrap());
    let distances = |world: &World| ids.map(|id| world.distance_on(id, 0).unwrap());
    // Whoever runs the world then puts them there without pushing anyone.
    let take_jumps =
        |world: &mut World| ids.map(|id| std::mem::take(&mut world.body_mut(id).unwrap().jumped));
    // Where they are, they stay.
    assert_eq!(world.pose(ids[0]).unwrap(), Pose::HOME);
    (0..50).for_each(|_| world.step());
    assert_eq!(distances(&world), [10.0, 4.0]);
    assert_eq!(take_jumps(&mut world), [true, false]);
    let result = |world: &World| world.get::<String>(ids[0], "result").unwrap();
    (0..100).for_each(|_| world.step());
    assert_eq!(distances(&world), [24.0, 18.0]);
    assert_eq!(take_jumps(&mut world), [true, true]);
    assert_eq!(result(&world), "24 0");
    // It lies 4 m into the bend of 5 m, and the wagon is still before it.
    let turned = world.pose(ids[0]).unwrap().yaw();
    assert!((turned - 0.8).abs() < 1e-3, "{turned}");
    let wagon = world.pose(ids[1]).unwrap();
    assert!(wagon.place().distance(Vec3::X * 14.0) < 1e-3 && wagon.yaw().abs() < 1e-3);
    (0..150).for_each(|_| world.step());
    assert_eq!(distances(&world), [6.0, 0.0]);
    assert_eq!(take_jumps(&mut world), [true, true]);
    assert_eq!(world.get::<f64>(ids[0], "count"), Ok(0.0));
}

#[test]
fn a_path_refuses_what_makes_no_sense() {
    for (code, expected) in [
        ("follow_path(self, 'road', 5)", "no path"),
        ("follow_path(self, 'rails', 5, 20, 1, 0, 'up')", "`nowhere`"),
        ("follow_path(self, 'rails', 5, 20, 1, -1)", "negative"),
        ("follow_path(find('nobody'), 'rails', 5)", "entity"),
        ("put_on_path(self, 'road', 5)", "no path"),
        ("put_on_path(self, 'rails', 5, 'up')", "`nowhere`"),
        ("put_on_path(self, 'rails')", "`distance` is missing"),
        ("put_on_path(find('wagon'), 'rails', 5)", "entity"),
        ("path_speed(find('wagon'))", "entity"),
    ] {
        let world = on_rails(&format!(
            "set(self, 'result', select(2, pcall(function() {code} end)))"
        ));
        let id = world.find("it").next().unwrap();
        let result: String = world.get(id, "result").unwrap();
        assert!(result.contains(expected), "{code}: {result}");
    }
    // Numbers that are far too large do no harm.
    let mut world = on_rails("follow_path(self, 'rails', 1e300, -1e300, 1e300, 1e300, nil, 1e300)");
    world.step();
    let id = world.find("it").next().unwrap();
    assert!(world.pose(id).unwrap().place().is_finite());
    let mut world = on_rails("put_on_path(self, 'rails', -1e300, nil, 1e300)");
    world.step();
    assert!(world.pose(id).unwrap().place().is_finite());
}

#[test]
fn a_script_draws_for_whoever_develops_the_game() {
    let code = "local a, b = vector.zero, vector.one
        debug_line(a, b)
        debug_box(a, b, vector.create(1, 2, 3))
        debug_sphere(a, 2, nil, 0.5)
        debug_label(b, 'here', vector.create(0, 255, 0), 60)
        set(self, 'number', get(self, 'number') + 1)";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    let id = world.create("test").unwrap();
    let mut board = Board::default();
    // Nobody looks, or only at something else.
    world.step();
    board.show(["triggers".into()]);
    board.collect(|| world.step());
    assert_eq!(world.get(id, "number"), Ok(2.0));
    assert_eq!(board.shapes().count(), 0);

    board.show([SCRIPTS.into()]);
    board.collect(|| world.step());
    let expected = [
        Shape::line(Vec3::ZERO, Vec3::ONE),
        Shape::cuboid(Vec3::ZERO, Vec3::ONE).color([1, 2, 3]),
        Shape::sphere(Vec3::ZERO, 2.0),
        Shape::label(Vec3::ONE, "here").color([0, 255, 0]),
    ];
    let shapes = |board: &Board| -> Vec<Shape> {
        let all = board.shapes().map(|(view, shape)| {
            assert_eq!(view, SCRIPTS);
            shape.clone()
        });
        all.collect()
    };
    assert_eq!(shapes(&board), expected);
    board.begin(Duration::from_millis(400));
    assert_eq!(shapes(&board), expected[2..]);
    board.begin(Duration::from_secs(1));
    assert_eq!(shapes(&board), expected[3..]);
    board.begin(Duration::from_secs(60));
    assert_eq!(shapes(&board), []);
}

#[test]
fn a_script_that_draws_too_much_or_wrong_does_no_harm() {
    let code = "for i = 1, 10000 do debug_line(vector.zero, vector.one, nil, 60) end
        debug_sphere(vector.zero, 1e300) debug_label(vector.zero, string.rep('\\n', 100000))";
    let mut world = world(&[("test.luau", &at_every_tick(code))]);
    world.create("test").unwrap();
    let mut board = Board::default();
    board.show([SCRIPTS.into()]);
    board.collect(|| world.step());
    assert_eq!(board.shapes().count(), MAX_SHAPES);
    // Mistakes are found also while nobody looks.
    for (code, why) in [
        ("debug_line(vector.zero)", "`to`"),
        ("debug_sphere(vector.zero, 1, nil, 61)", "from 0 to 60"),
        ("debug_sphere(vector.zero, 1, nil, -1)", "from 0 to 60"),
        ("debug_sphere(vector.zero, 1, nil, 0/0)", "`seconds`"),
        (
            "debug_box(vector.zero, vector.one, vector.create(0, 0, 256))",
            "from 0 to 255",
        ),
    ] {
        let mistake = mistake(code);
        assert!(mistake.contains(why), "{code}: {mistake}");
    }
}
