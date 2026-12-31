// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Scripts that change while a game runs.

use game_scripts::{File, Scripts, Times};
use script_luau::LuauModule;
use std::time::Duration;
use world::{EntityId, EntityType, EntityTypes, World};

const LONG: Duration = Duration::from_secs(20);

struct Game {
    world: World,
    scripts: Scripts,
}

fn files(files: &[(&str, &str)]) -> Vec<File> {
    let files = files.iter().map(|(name, source)| File {
        name: name.to_string(),
        source: source.to_string(),
        is_replaceable: name.starts_with("packages/"),
    });
    files.collect()
}

impl Game {
    fn new(scripts: &[(&str, &str)]) -> Self {
        let mut registry = modules::assemble(&[&LuauModule]).unwrap();
        let mut types = EntityTypes::default();
        types.register(EntityType::new("door", "")).unwrap();
        let times = Times {
            step: LONG,
            call: LONG,
        };
        let languages = registry.take().unwrap();
        let (scripts, errors) = Scripts::load(files(scripts), languages, times, &mut types);
        assert_eq!(errors, []);
        Self {
            world: World::new(types, Duration::from_millis(10)),
            scripts,
        }
    }

    /// Returns what is wrong.
    fn reload(&mut self, scripts: &[(&str, &str)]) -> Vec<String> {
        let (types, errors) = self.scripts.reload(files(scripts));
        for entity_type in types {
            self.world.change_type(entity_type).unwrap();
        }
        self.world.step();
        errors.iter().map(ToString::to_string).collect()
    }

    fn count(&self, id: EntityId) -> f64 {
        self.world.get(id, "count").unwrap()
    }
}

/// Adds this much at every step.
fn counter(name: &str, by: u32) -> String {
    format!(
        "entity_type('{name}', '') state('count', 0, '') local calls = 0
        function tick(self)
            calls += 1
            set(self, 'count', get(self, 'count') + {by} + calls / 10)
        end"
    )
}

fn is_about(value: f64, expected: f64) -> bool {
    (value - expected).abs() < 1e-6
}

#[test]
fn a_changed_script_goes_on_with_its_entities() {
    let [one, ten] = [1, 10].map(|by| counter("a", by));
    let other = counter("b", 1);
    let mut game = Game::new(&[("a.luau", &one), ("b.luau", &other)]);
    let [a, b] = ["a", "b"].map(|name| game.world.create(name).unwrap());
    game.world.step();

    assert!(
        game.reload(&[("a.luau", &ten), ("b.luau", &other)])
            .is_empty()
    );
    // The first call of a new script, and the second of one that did not change.
    assert!(is_about(game.count(a), 1.1 + 10.1), "{}", game.count(a));
    assert!(is_about(game.count(b), 1.1 + 1.2), "{}", game.count(b));
}

#[test]
fn a_mistake_leaves_the_old_script_running_and_is_told_once() {
    let mut game = Game::new(&[("a.luau", &counter("a", 1))]);
    let id = game.world.create("a").unwrap();
    game.world.step();
    let broken = [("a.luau", "entity_type('a', '')\nfunction tick(")];
    let mistakes = game.reload(&broken);
    assert!(mistakes[0].starts_with("a.luau:2: "), "{mistakes:?}");
    assert!(is_about(game.count(id), 1.1 + 1.2));
    assert!(game.reload(&broken).is_empty());

    let endless = [("a.luau", "while true do end")];
    let mistakes = game.reload(&endless);
    assert_eq!(mistakes, ["a.luau:1: stopped, because it took too long"]);
    // A file that is missing for a moment changes nothing either.
    assert!(game.reload(&[]).is_empty());
    assert!(is_about(game.count(id), 1.1 + 1.2 + 1.3 + 1.4 + 1.5));

    assert!(game.reload(&[("a.luau", &counter("a", 10))]).is_empty());
    assert!(is_about(game.count(id), 6.5 + 10.1));
}

#[test]
fn files_can_be_added_and_renamed_but_not_take_a_type_from_another() {
    let [one, ten] = [1, 10].map(|by| counter("a", by));
    let mut game = Game::new(&[("packages/p/a.luau", &one)]);
    let id = game.world.create("a").unwrap();
    game.world.step();

    // The project's own comes before that of a package.
    let own = [("a.luau", &*ten), ("packages/p/a.luau", &one)];
    assert!(game.reload(&own).is_empty());
    assert!(is_about(game.count(id), 1.1 + 10.1));
    let changed = counter("a", 5);
    let own = [("a.luau", &*ten), ("packages/p/a.luau", &changed)];
    assert!(game.reload(&own).is_empty());
    assert!(is_about(game.count(id), 11.2 + 10.2));

    let door = counter("door", 1);
    let new = counter("new", 1);
    let list = [
        ("a.luau", &*ten),
        ("b.luau", &one),
        ("c.luau", &door),
        ("d.luau", &new),
    ];
    let taken = "the name is already taken";
    assert_eq!(
        game.reload(&list),
        [
            format!("b.luau: can't register entity type \"a\": {taken} by a.luau"),
            format!("c.luau: can't register entity type \"door\": {taken}"),
        ]
    );
    game.world.create("new").unwrap();

    let before = game.count(id);
    assert!(game.reload(&[("renamed.luau", &one)]).is_empty());
    assert!(is_about(game.count(id), before + 1.1));
}
