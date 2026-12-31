// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Weapons that `projects/range` builds from scripts alone, on a range: what they break,
//! and the damage they tell, also on a slow connection.

mod level;

use glam::{Vec3, vec3};
use level::Game;
use net_memory::Network;
use physics_api::Command;
use std::time::Duration;
use world::EffectKind;

/// Players take a weapon in the south, and shoot to the west. Between the things is
/// room for grenades, so that they get close to the target.
const MAP: &[u8] = include_bytes!("projects/range/maps/start.map");

const RANGE: Vec3 = vec3(1.6, 6.8, 0.0);
const TARGET: Vec3 = vec3(-7.9, 6.7, 1.5);

impl Game {
    /// The same with the left mouse button.
    fn fire(&mut self, target: Vec3) {
        let aim = self.aim(target);
        self.players[0].hold(&["fire"]);
        for _ in 0..6 {
            self.step_first(aim);
        }
        self.players[0].hold(&[]);
        for _ in 0..6 {
            self.step_first(aim);
        }
    }

    /// What the first player holds.
    fn item(&self) -> Option<String> {
        self.players[0].held().map(|item| item.name().to_string())
    }

    /// A number that the script of that item keeps, as the player knows it.
    fn number(&self, name: &str) -> f32 {
        let (_, numbers) = self.players[0].own_item().unwrap();
        let number = numbers.iter().find(|(other, _)| *other == name);
        number.unwrap_or_else(|| panic!("no `{name}`")).1
    }

    /// Messages on the screen of a player since the last call.
    fn messages(&mut self, player: usize) -> Vec<String> {
        let effects = self.players[player].take_effects().into_iter();
        let texts = effects.filter_map(|effect| match effect.kind() {
            EffectKind::Message(text) => Some(text.clone()),
            _ => None,
        });
        texts.collect()
    }
}

/// The first player is on the range with a weapon.
fn on_range(weapon: &str, network: Network, players: usize) -> Game {
    let mut game = Game::new(MAP, network, players);
    let x = match weapon {
        "pistol" => 0.4,
        "shotgun" => 1.3,
        "crowbar" => 2.2,
        "grenade" => 3.1,
        _ => panic!("no rack for {weapon}"),
    };
    game.walk(vec3(x, 3.2, 0.0));
    game.press(vec3(x, 2.1, 1.35));
    game.stand(0.3);
    assert_eq!(game.item().as_deref(), Some(weapon));
    game.walk(vec3(1.6, 4.4, 0.0));
    game.walk(RANGE);
    game.stand(0.5);
    game
}

#[test]
fn a_key_of_the_game_empties_the_hands() {
    let mut game = on_range("pistol", Network::default(), 2);
    game.players[1].hold(&["put-away"]);
    game.stand(0.2);
    assert_eq!(game.item().as_deref(), Some("pistol"));
    game.players[0].hold(&["put-away"]);
    game.stand(0.2);
    assert_eq!(game.item(), None);
}

/// Alone, and with 200 ms there and back.
fn networks() -> [Network; 2] {
    [0, 100].map(|delay| Network::with_faults(Duration::from_millis(delay), 0))
}

#[test]
fn guns_break_things_on_the_range_and_the_target_tells_the_damage() {
    networks().into_iter().for_each(try_guns);
}

fn try_guns(network: Network) {
    let mut game = on_range("pistol", network.clone(), 1);
    assert!(!game.is_broken("range-glass"));
    game.fire(vec3(-5.4, 7.5, 0.9));
    game.stand(0.5);
    assert!(game.is_broken("range-glass"));
    game.fire(TARGET);
    game.stand(0.5);
    assert_eq!(game.messages(0), ["Target: 8"]);

    let mut game = on_range("shotgun", network, 1);
    assert!(!game.is_broken("range-stone"));
    // Close enough that pellets hit it wherever chance sends them.
    game.walk(vec3(-3.0, 6.5, 0.0));
    game.stand(0.5);
    game.fire(vec3(-5.0, 6.0, 0.5));
    game.stand(1.0);
    assert!(game.is_broken("range-stone"));
    game.messages(0);
    // From close by, where all pellets hit.
    game.walk(vec3(-3.0, 4.4, 0.0));
    game.walk(vec3(-5.1, 4.4, 0.0));
    game.walk(vec3(-5.1, 6.4, 0.0));
    game.stand(0.5);
    game.fire(TARGET);
    game.stand(0.5);
    assert_eq!(game.messages(0), ["Target: 40"]);
}

#[test]
fn a_crowbar_breaks_what_is_close() {
    networks().into_iter().for_each(try_crowbar);
}

fn try_crowbar(network: Network) {
    let mut game = on_range("crowbar", network, 1);
    game.walk(vec3(-4.4, 6.8, 0.0));
    game.walk(vec3(-4.7, 7.6, 0.0));
    game.stand(0.5);
    assert!(!game.is_broken("range-glass"));
    game.fire(vec3(-5.4, 7.6, 1.2));
    game.stand(0.5);
    assert!(game.is_broken("range-glass") && !game.is_broken("range-wood"));
}

#[test]
fn a_grenade_breaks_things_on_the_range_and_hits_the_target() {
    networks().into_iter().for_each(try_grenade);
}

fn try_grenade(network: Network) {
    let mut game = on_range("grenade", network, 1);
    game.fire(TARGET);
    game.stand(2.0);
    let names = ["range-wood", "range-glass", "range-metal", "range-stone"];
    assert!(!names.iter().any(|name| game.is_broken(name)));
    assert!(game.messages(0).is_empty());
    game.stand(1.5);
    assert!(names.iter().any(|name| game.is_broken(name)));
    assert!(game.moved("range-crate") > 0.05);
    let messages = game.messages(0);
    let [message] = &messages[..] else {
        panic!("{messages:?}");
    };
    let damage = message.strip_prefix("Target: ").unwrap();
    assert!((1..=100).contains(&damage.parse::<u32>().unwrap()));
}

#[test]
fn a_grenade_lifts_players_who_are_too_close() {
    let mut game = on_range("grenade", Network::default(), 1);
    // Straight down, almost.
    game.fire(game.at(0) + vec3(-0.2, 0.0, 0.0));
    game.stand(2.0);
    assert!(game.messages(0).is_empty());
    let mut highest = 0.0_f32;
    for _ in 0..90 {
        game.stand(0.02);
        highest = highest.max(game.at(0).z);
    }
    assert!(highest > 0.3, "{highest}");
    let messages = game.messages(0);
    let damage = messages
        .iter()
        .find_map(|m| m.strip_prefix("Yourself, body: "));
    assert!(damage.unwrap().parse::<u32>().unwrap() > 40, "{messages:?}");
}

#[test]
fn every_weapon_fires_with_the_click_on_a_slow_connection() {
    let [_, slow] = networks();
    for (weapon, left) in [
        ("pistol", Some(16.0)),
        ("shotgun", Some(7.0)),
        ("crowbar", None),
        ("grenade", Some(4.0)),
    ] {
        let mut game = on_range(weapon, slow.clone(), 1);
        assert_eq!(game.number("ready"), 0.0);
        game.players[0].hold(&["fire"]);
        game.step_first(Command::default());
        let ready = game.number("ready");
        assert!(ready > 0.0, "{weapon}");
        let is_left = |game: &Game| left.is_none_or(|left| game.number("magazine") == left);
        assert!(is_left(&game), "{weapon}");
        game.players[0].hold(&[]);
        game.stand(0.3);
        // The server agrees.
        assert_eq!(game.number("ready"), ready, "{weapon}");
        assert!(is_left(&game), "{weapon}");
    }
}

/// How many ticks later the magazine has another number, while the player holds these keys.
fn until_the_magazine_changes(game: &mut Game, held: &[&str]) -> u32 {
    let before = game.number("magazine");
    game.players[0].hold(held);
    let change = (1..300).find(|_| {
        game.step_first(Command::default());
        game.number("magazine") != before
    });
    change.expect("nothing changes")
}

fn empty_the_magazine(game: &mut Game) {
    while game.number("magazine") > 0.0 {
        until_the_magazine_changes(game, &["fire"]);
        game.players[0].hold(&[]);
        game.stand(0.3);
    }
}

#[test]
fn a_pistol_keeps_its_pace_and_reloads() {
    for network in networks() {
        let mut game = on_range("pistol", network, 1);
        let left = |game: &Game| (game.number("magazine"), game.number("spare"));
        assert_eq!(until_the_magazine_changes(&mut game, &["fire"]), 1);
        // One press is one shot.
        for _ in 0..60 {
            game.step_first(Command::default());
        }
        assert_eq!(left(&game), (16.0, 34.0));

        // One that comes too early counts if it is held, and else it doesn't.
        game.players[0].hold(&[]);
        game.stand(0.1);
        assert_eq!(until_the_magazine_changes(&mut game, &["fire"]), 1);
        game.players[0].hold(&[]);
        game.stand(0.1);
        assert_eq!(until_the_magazine_changes(&mut game, &["fire"]), 12);
        game.players[0].hold(&[]);
        game.stand(0.1);
        game.players[0].hold(&["fire"]);
        game.stand(0.1);
        game.players[0].hold(&[]);
        game.stand(0.5);
        assert_eq!(left(&game), (14.0, 34.0));

        // Nothing stops a reload, and it takes only what is missing.
        game.players[0].hold(&["reload"]);
        game.stand(0.1);
        assert_eq!(until_the_magazine_changes(&mut game, &["fire"]), 85);
        game.stand(0.5);
        assert_eq!(left(&game), (17.0, 31.0));
        game.players[0].hold(&[]);
        game.stand(0.1);

        // An empty one reloads with a press, once for each magazine.
        for spare in [14.0, 0.0] {
            empty_the_magazine(&mut game);
            until_the_magazine_changes(&mut game, &["fire"]);
            game.players[0].hold(&[]);
            game.stand(0.3);
            assert_eq!(game.number("spare"), spare);
        }
        // Then it only clicks.
        empty_the_magazine(&mut game);
        game.players[0].take_sounds();
        game.players[0].hold(&["fire", "reload"]);
        game.stand(0.5);
        let sounds = game.players[0].take_sounds();
        let names: Vec<_> = sounds.iter().map(|sound| sound.name()).collect();
        assert_eq!(names, ["click"]);
        assert_eq!(left(&game), (0.0, 0.0));
    }
}

#[test]
fn a_shot_at_another_player_is_told_with_a_slow_connection() {
    let network = Network::with_faults(Duration::from_millis(100), 0);
    let mut game = on_range("pistol", network, 2);
    // The other one is still where they started, at the far end.
    let other = game.players[0].figures(game.now)[0].position;
    assert!(other.distance(vec3(12.6, 7.0, 0.0)) < 0.1, "{other}");
    game.fire(other + Vec3::Z * 1.1);
    game.stand(0.5);
    assert_eq!(game.messages(0), ["Player, chest: 8"]);
    assert!(game.messages(1).is_empty());
}
