// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::TICKS_PER_SECOND;
use weapons::{Attack, Weapon};

#[test]
fn the_examples_in_the_guide_work() {
    let guide = include_str!("../../../docs/weapons.md").replace("\r\n", "\n");
    let mut examples = vec![String::new()];
    for line in guide.lines() {
        match line.strip_prefix("    ") {
            Some(line) => *examples.last_mut().unwrap() += &format!("{line}\n"),
            None if line.is_empty() => *examples.last_mut().unwrap() += "\n",
            None => examples.push(String::new()),
        }
    }
    examples.retain(|example| example.contains("kind ="));
    let read = |text: &String| Weapon::read(text.as_bytes(), TICKS_PER_SECOND);
    let weapons: Result<Vec<Weapon>, _> = examples.iter().map(read).collect();
    let weapons = weapons.unwrap_or_else(|error| panic!("{error}"));
    let names: Vec<&str> = weapons.iter().map(|weapon| weapon.model.name()).collect();
    assert_eq!(names, ["pistol", "shotgun", "crowbar", "grenade"]);
    assert!(matches!(weapons[1].attack, Attack::Bullets { pellets, .. } if pellets > 1));
    assert!(matches!(weapons[2].attack, Attack::Melee { .. }));
    assert!(matches!(&weapons[3].attack, Attack::Thrown(flight) if flight.bounces));
}
