// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Scripts that change while a game runs.

use game_scripts::{File, Scripts, Times};
use script_luau::LuauModule;
use std::time::Duration;
use world::{Channel, EntityId, EntityType, EntityTypes, Message, PlayerId, Said, TalkText, World};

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

#[test]
fn a_type_passes_to_another_file_once_its_own_gives_it_up() {
    let [a, b, x] = ["a", "b", "x"].map(|name| counter(name, 1));
    let a10 = counter("a", 10);
    let mut game = Game::new(&[("a.luau", &a), ("b.luau", &b)]);
    let id = game.world.create("a").unwrap();
    // The first call of a new script adds its number and 0.1.
    let added = |game: &mut Game, files: &[(&str, &str)], errors: usize| {
        let before = game.count(id);
        assert_eq!(game.reload(files).len(), errors);
        game.count(id) - before
    };
    // Both change their types in one go.
    let swapped = [("a.luau", &*b), ("b.luau", &*a10)];
    assert!(is_about(added(&mut game, &swapped, 0), 10.1));

    // One is refused, until the other file defines something else.
    let both = [("a.luau", &*a), ("b.luau", &*a10)];
    assert!(is_about(added(&mut game, &both, 1), 10.2));
    assert!(is_about(added(&mut game, &both, 0), 10.3));
    let free = [("a.luau", &*a), ("b.luau", &*x)];
    assert!(is_about(added(&mut game, &free, 0), 1.1));

    // A file comes back as it was.
    assert!(is_about(added(&mut game, &[("c.luau", &a10)], 0), 10.1));
    assert!(is_about(added(&mut game, &[("a.luau", &a)], 0), 1.1));
}

#[test]
fn a_slow_script_takes_no_time_from_others_and_can_come_again() {
    let mut game = Game::new(&[("b.luau", &counter("b", 1))]);
    let id = game.world.create("b").unwrap();
    let ten = counter("b", 10);
    let endless = ("a.luau", "while true do end");
    assert_eq!(game.reload(&[endless, ("b.luau", &ten)]).len(), 1);
    assert!(is_about(game.count(id), 10.1));
    // It is tried again, but that is no news.
    assert!(game.reload(&[endless, ("b.luau", &ten)]).is_empty());
}

#[test]
fn a_new_function_hears_only_of_what_happens_from_now_on() {
    let plain = "entity_type('a', '') state('count', 0, '')";
    let told = "function told(self) set(self, 'count', get(self, 'count') + 1) end";
    let hears = format!("{plain} {told}");
    let hears_still = format!("{hears} local changed = true");
    let mut game = Game::new(&[("a.luau", plain)]);
    let id = game.world.create("a").unwrap();
    let tell = |game: &mut Game| game.world.tell(Message::new("hey", vec![]).unwrap());
    tell(&mut game);
    game.world.step();
    assert!(game.reload(&[("a.luau", &hears)]).is_empty());
    assert_eq!(game.count(id), 0.0);
    // What waits for a function that was there before is not lost.
    tell(&mut game);
    assert!(game.reload(&[("a.luau", &hears_still)]).is_empty());
    assert_eq!(game.count(id), 1.0);

    let say = |game: &mut Game| {
        game.world.add_said(Said {
            player: PlayerId::from_bits(1),
            channel: Channel::default(),
            text: TalkText::new("hey").unwrap(),
        });
    };
    say(&mut game);
    game.world.step();
    let said = hears.replace("told", "said");
    assert!(game.reload(&[("a.luau", &said)]).is_empty());
    assert_eq!(game.count(id), 1.0);
    say(&mut game);
    game.world.step();
    assert_eq!(game.count(id), 2.0);
}
