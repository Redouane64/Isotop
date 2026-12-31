// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text files about weapons.

use crate::{Shape, Target};
use game_shared::TICKS_PER_SECOND;
use std::time::Duration;
use weapons::{Attack, Gun, Weapon, directions};

const BULLETS: &str = "kind = \"bullets\"\nmodel = \"shotgun\"\ndamage = 5\nrange = 40\n\
    pellets = 8\nspread = 5.5\nseconds_between_shots = 0.9\nautomatic = true\nmagazine = 8\n\
    spare = 16\nmax_spare = 64\nreload_seconds = 2.5\n[sounds]\nfire = \"shot\"\n\
    empty = \"click\"\nreload = \"pump\"\n[actions]\nfire = \"shoot\"\nreload = \"reload\"\n";
const MELEE: &str = "kind = \"melee\"\nmodel = \"crowbar\"\n";
const THROWN: &str = "kind = \"thrown\"\nmodel = \"grenade\"\nspeed = 14\nbounces = true\n\
    [explosion]\nafter = 3\nradius = 5\ndamage = 100\n";
const PROJECTILE: &str = "kind = \"projectile\"\nmodel = \"crossbow\"\ndamage = 50\n";

pub const WEAPON: Target = Target {
    name: "weapon",
    readers: &["weapons::Weapon::read", "weapons::file::read"],
    shape: Shape::Text(&[
        "=",
        "[explosion]",
        "[sounds]",
        "\"bullets\"",
        "\"melee\"",
        "\"projectile\"",
        "\"thrown\"",
        "\"../a\"",
        "true",
        "false",
        "0",
        "0.05",
        "45",
        "1000",
        "9999",
        "65536",
        "-1",
        "nan",
        "inf",
        "1e400",
        "9223372036854775808",
    ]),
    seeds: || {
        vec![
            BULLETS.into(),
            MELEE.into(),
            THROWN.into(),
            PROJECTILE.into(),
        ]
    },
    max_len: 4096,
    max_memory: 1 << 20,
    max_time: Duration::from_secs(3),
    run: |input| match Weapon::read(input, TICKS_PER_SECOND) {
        Ok(weapon) => {
            check(&weapon);
            true
        }
        Err(error) => {
            assert!(!error.message.is_empty() && error.message.chars().count() <= 700);
            assert!(!error.message.contains(char::is_control));
            false
        }
    },
};

/// What the game may rely on.
fn check(weapon: &Weapon) {
    assert!((3..=600).contains(&weapon.ticks_between_shots));
    match &weapon.attack {
        Attack::Bullets {
            damage,
            range,
            pellets,
            spread,
        } => {
            assert!((0.0..=1000.0).contains(damage) && (0.1..=1000.0).contains(range));
            assert!((1..=32).contains(pellets));
            for direction in directions(*pellets, *spread, (1.0, 0.5), 1, 1) {
                assert!((direction.length() - 1.0).abs() < 1e-5);
            }
        }
        Attack::Melee { damage, range } => {
            assert!((0.0..=1000.0).contains(damage) && (0.1..=1000.0).contains(range));
            assert_eq!(weapon.ammunition, None);
        }
        Attack::Projectile(flight) | Attack::Thrown(flight) => {
            assert!((0.1..=200.0).contains(&flight.speed));
            match &flight.explosion {
                Some(explosion) => {
                    assert!((0.1..=50.0).contains(&explosion.radius));
                    assert!(explosion.after_ticks.is_some() || !flight.bounces);
                }
                None => assert!(flight.damage > 0.0),
            }
        }
    }
    if let Some(ammunition) = &weapon.ammunition {
        assert!((1..=1000).contains(&ammunition.magazine));
        assert!(ammunition.spare <= ammunition.max_spare && ammunition.max_spare <= 9999);
        assert!((6..=1200).contains(&ammunition.reload_ticks));
    }
    let mut gun = Gun::new(weapon, 0);
    assert!(gun.step(weapon, 0, true, false).is_some());
}
