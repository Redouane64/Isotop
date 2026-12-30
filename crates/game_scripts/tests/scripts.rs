// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts can do to a world, and what they can't.

mod common;

use common::LONG;
use game_scripts::Times;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use world::{MapEntity, Vec3, World};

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

#[derive(Clone, Default)]
struct Written(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Written {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs this and returns the log.
fn logged(run: impl FnOnce()) -> String {
    let written = Written::default();
    let writer = written.clone();
    let log = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(log, run);
    String::from_utf8(written.0.lock().unwrap().clone()).unwrap()
}

#[test]
fn a_type_looks_like_one_of_the_engine() {
    let script = "entity_type('lamp', 'Shines')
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
    let lamp = world.types().get("lamp").unwrap();
    assert!(lamp.is_activatable() && lamp.does_need_shapes());
    let properties: Vec<_> = lamp.properties().iter().map(|p| p.name.as_str()).collect();
    let expected = [
        "power", "at", "on", "friend", "target", "count", "use", "timer",
    ];
    assert_eq!(properties, expected);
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
            "entity_type('l', 'x') for i = 1, 33 do property('p' .. i, 1, 'x') end",
        ),
        (
            "m.luau",
            "entity_type('m', 'x') state('s', string.rep('a', 1025), 'x')",
        ),
        ("n.toy", "entity_type \"n\"\n"),
    ];
    let (types, errors) = common::types(&files, NO_HURRY);
    let expected = [
        "a.luau:1: `property`: call `entity_type` first",
        "b.luau:2: `entity_type`: a name needs small letters, digits and `_`, at most 64, and a letter first",
        "c.luau:2: `entity_type`: a script defines one entity type, and this one has its own",
        "e.luau:3: `property`: the engine has a property `timer` of its own",
        "f.luau: the script does not call `entity_type`, so it defines nothing",
        "h.luau: can't register entity type \"good\": the name is already taken",
        "i.luau: can't register entity type \"door\": the name is already taken",
        "j.luau:2: `log`: this only works in a function that the engine calls",
        "k.txt: no language in this build reads this file",
        "l.luau:1: `property`: an entity can have 32 properties",
        "m.luau:1: `state`: a text can have 1024 bytes",
        "n.toy:1: `entity_type`: `description` is missing, it must be: text",
    ];
    assert_eq!(errors, expected);
    assert!(types.get("good").is_some());
}

#[test]
fn the_functions_of_the_engine_do_what_they_say() {
    let checks = [
        ("name(find('gate'))", "gate"),
        ("tostring(find('nobody'))", "nil"),
        ("tostring(find('gate', 2))", "nil"),
        ("tostring(get(find('gate'), 'speed'))", "2"),
        ("tostring(exists(self))", "true"),
        ("tostring(time())", "0"),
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
            "only the script of `door`",
        ),
        ("set_timer(find('gate'), 1)", "only the script of `door`"),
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
        ("find('gate', 0)", "from 1"),
        ("find('gate', -1e300)", "from 1"),
        ("random(1, 0)", "above"),
        ("random(-1.7e308, 1.7e308)", "too far"),
        ("property('late', 1, 'x')", "outside every function"),
    ] {
        let found = mistake(code);
        assert!(found.contains(expected), "{code}: {found}");
    }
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
            find('x', 1e300)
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
    for _ in 0..101 {
        world.step();
    }
    assert_eq!(ran(&world), 100);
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
        first.contains(r#"script="scripts/loud.luau" text="line 1\nERROR fake""#),
        "{first}"
    );
}

#[test]
fn the_list_of_functions_is_up_to_date() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/script-functions.md"
    );
    let start = "# Functions for scripts\n\n\
        What a script on the server can call. [Scripts](scripts.md) shows how to use them. This \
        list is made from the code: `UPDATE_DOCS=1 cargo test -p game_scripts` writes it.\n\n";
    let list = start.to_string() + game_scripts::functions().to_markdown().trim_end() + "\n";
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(path, &list).unwrap();
    }
    let written = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert!(
        written == list,
        "run UPDATE_DOCS=1 cargo test -p game_scripts"
    );
}
