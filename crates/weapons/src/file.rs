// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text file about a weapon.

use crate::{Actions, Ammunition, Attack, Explosion, Flight, Sounds, Weapon};
use project::{Error, Number, SettingsFile, number_within};
use serde::{Deserialize, Deserializer};
use world::{Item, Sound, is_name};

/// As long as the names of sounds.
const MAX_NAME: usize = Sound::MAX_NAME;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WeaponFile {
    kind: Kind,
    model: Model,
    seconds_between_shots: Option<Interval>,
    #[serde(default)]
    automatic: bool,
    damage: Option<Damage>,
    range: Option<Range>,
    pellets: Option<Number<1, 32>>,
    spread: Option<Spread>,
    speed: Option<Speed>,
    bounces: Option<bool>,
    explosion: Option<ExplosionEntry>,
    magazine: Option<Number<1, 1000>>,
    spare: Option<Number<0, 9999>>,
    max_spare: Option<Number<0, 9999>>,
    reload_seconds: Option<Reload>,
    #[serde(default)]
    sounds: SoundsEntry,
    #[serde(default)]
    actions: ActionsEntry,
}

impl SettingsFile for WeaponFile {
    const FILE: &str = "weapon";
    const REQUIRED: &[(&str, &str)] = &[
        ("kind", "one of `bullets`, `melee`, `projectile`, `thrown`"),
        (
            "model",
            "the name of a file in the models folder without its ending",
        ),
        ("radius", "how far the explosion reaches, in metres"),
        ("damage", "what the explosion does in its middle"),
    ];
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Bullets,
    Melee,
    Projectile,
    Thrown,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct ExplosionEntry {
    after: Option<Fuse>,
    radius: Radius,
    damage: Damage,
    sound: Option<Name>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct SoundsEntry {
    fire: Option<Name>,
    empty: Option<Name>,
    reload: Option<Name>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct ActionsEntry {
    fire: Option<Name>,
    reload: Option<Name>,
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Model(Item);

impl TryFrom<String> for Model {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        Item::new(&name).map(Self)
    }
}

/// Of a sound or an action.
#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Name(String);

impl TryFrom<String> for Name {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        match is_name(&name, MAX_NAME) {
            true => Ok(Self(name)),
            false => Err(format!(
                "a name needs small letters, digits, `-` and `_`, at most {MAX_NAME}"
            )),
        }
    }
}

macro_rules! number {
    ($name:ident, $range:expr) => {
        struct $name(f64);

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                number_within(deserializer, $range).map(Self)
            }
        }
    };
}

number!(Interval, 0.05..=10.0);
number!(Damage, 0.0..=1000.0);
number!(Range, 0.1..=1000.0);
number!(Spread, 0.0..=45.0);
number!(Speed, 0.1..=200.0);
number!(Fuse, 0.1..=60.0);
number!(Radius, 0.1..=50.0);
number!(Reload, 0.1..=20.0);

pub fn read(file: &[u8], ticks_per_second: u32) -> Result<Weapon, Error> {
    let file: WeaponFile = project::parse(file)?;
    check(&file)?;
    let ticks = |seconds: f64| ((seconds * f64::from(ticks_per_second)).round() as u32).max(1);
    let damage = |usual: f64| file.damage.as_ref().map_or(usual, |n| n.0) as f32;
    let range = |usual: f64| file.range.as_ref().map_or(usual, |n| n.0) as f32;
    let flight = |usual_speed: f64| Flight {
        damage: damage(0.0),
        speed: file.speed.as_ref().map_or(usual_speed, |n| n.0) as f32,
        bounces: file.bounces.unwrap_or(false),
        explosion: file.explosion.as_ref().map(|entry| Explosion {
            after_ticks: entry.after.as_ref().map(|n| ticks(n.0)),
            radius: entry.radius.0 as f32,
            damage: entry.damage.0 as f32,
            sound: entry.sound.as_ref().map(|name| name.0.clone()),
        }),
    };
    let attack = match file.kind {
        Kind::Bullets => Attack::Bullets {
            damage: damage(10.0),
            range: range(100.0),
            pellets: file.pellets.map_or(1, |n| n.0 as u8),
            spread: file.spread.as_ref().map_or(0.0, |n| n.0) as f32,
        },
        Kind::Melee => Attack::Melee {
            damage: damage(10.0),
            range: range(1.0),
        },
        Kind::Projectile => Attack::Projectile(flight(30.0)),
        Kind::Thrown => Attack::Thrown(flight(12.0)),
    };
    let spare = file.spare.map_or(0, |n| n.0 as u16);
    let ammunition = (file.kind != Kind::Melee).then(|| Ammunition {
        magazine: file.magazine.map_or(10, |n| n.0 as u16),
        spare,
        max_spare: file.max_spare.map_or(spare, |n| n.0 as u16),
        reload_ticks: ticks(file.reload_seconds.as_ref().map_or(1.5, |n| n.0)),
    });
    let name = |name: Option<Name>| name.map(|name| name.0);
    Ok(Weapon {
        model: file.model.0,
        attack,
        ticks_between_shots: ticks(file.seconds_between_shots.map_or(0.5, |n| n.0)),
        automatic: file.automatic,
        ammunition,
        sounds: Sounds {
            fire: name(file.sounds.fire),
            empty: name(file.sounds.empty),
            reload: name(file.sounds.reload),
        },
        actions: Actions {
            fire: name(file.actions.fire),
            reload: name(file.actions.reload),
        },
    })
}

/// Finds settings that make no sense together.
fn check(file: &WeaponFile) -> Result<(), Error> {
    use Kind::{Bullets, Melee, Projectile, Thrown};
    let fail = |message: String, fix: &str| {
        Err(Error {
            file: WeaponFile::FILE.into(),
            line: None,
            message,
            fix: Some(fix.into()),
        })
    };
    let flies: &[Kind] = &[Projectile, Thrown];
    let loads: &[Kind] = &[Bullets, Projectile, Thrown];
    for (name, is_there, kinds) in [
        ("range", file.range.is_some(), &[Bullets, Melee][..]),
        ("pellets", file.pellets.is_some(), &[Bullets]),
        ("spread", file.spread.is_some(), &[Bullets]),
        ("speed", file.speed.is_some(), flies),
        ("bounces", file.bounces.is_some(), flies),
        ("explosion", file.explosion.is_some(), flies),
        ("magazine", file.magazine.is_some(), loads),
        ("spare", file.spare.is_some(), loads),
        ("max_spare", file.max_spare.is_some(), loads),
        ("reload_seconds", file.reload_seconds.is_some(), loads),
        ("sounds.empty", file.sounds.empty.is_some(), loads),
        ("sounds.reload", file.sounds.reload.is_some(), loads),
        ("actions.reload", file.actions.reload.is_some(), loads),
    ] {
        if is_there && !kinds.contains(&file.kind) {
            let kind = match file.kind {
                Bullets => "bullets",
                Melee => "melee",
                Projectile => "projectile",
                Thrown => "thrown",
            };
            let message = format!("`{name}` does nothing for the kind \"{kind}\"");
            return fail(message, "remove it, or choose another kind");
        }
    }
    let hits = match &file.damage {
        Some(damage) => damage.0 > 0.0,
        None => !flies.contains(&file.kind),
    };
    let explosion = file.explosion.as_ref();
    if !hits && explosion.is_none_or(|explosion| explosion.damage.0 == 0.0) {
        let fix = match flies.contains(&file.kind) {
            true => "add damage, or an explosion with damage",
            false => "raise damage",
        };
        return fail("the weapon does no damage".into(), fix);
    }
    if file.bounces == Some(true) && explosion.is_some_and(|explosion| explosion.after.is_none()) {
        let message = "what bounces does not explode when it hits something".into();
        return fail(message, "add after to the explosion, or remove bounces");
    }
    let spare = file.spare.map_or(0, |n| n.0);
    if let Some(Number(most)) = file.max_spare
        && spare > most
    {
        let message = format!("spare is {spare}, but max_spare is only {most}");
        return fail(message, "raise max_spare, or lower spare");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weapon(text: &str) -> Weapon {
        Weapon::read(text.as_bytes(), 60).unwrap()
    }

    #[test]
    fn the_defaults_make_a_weapon() {
        let gun = weapon("kind = \"bullets\"\nmodel = \"pistol\"");
        assert_eq!(gun.model.name(), "pistol");
        assert_eq!((gun.ticks_between_shots, gun.automatic), (30, false));
        let attack = Attack::Bullets {
            damage: 10.0,
            range: 100.0,
            pellets: 1,
            spread: 0.0,
        };
        assert_eq!(gun.attack, attack);
        let ammunition = Ammunition {
            magazine: 10,
            spare: 0,
            max_spare: 0,
            reload_ticks: 90,
        };
        assert_eq!(gun.ammunition, Some(ammunition));
        let crowbar = weapon("kind = \"melee\"\nmodel = \"crowbar\"");
        assert_eq!(crowbar.ammunition, None);
    }

    #[test]
    fn seconds_become_the_nearest_ticks() {
        for (seconds, ticks) in [("0.05", 3), ("0.1", 6), ("0.109", 7), ("10", 600)] {
            let text =
                format!("kind = \"melee\"\nmodel = \"a\"\nseconds_between_shots = {seconds}");
            assert_eq!(weapon(&text).ticks_between_shots, ticks, "{seconds}");
        }
    }

    #[test]
    fn as_much_spare_as_at_the_start_unless_the_file_says_more() {
        for (more, most) in [("", 20), ("max_spare = 50", 50)] {
            let text = format!("kind = \"bullets\"\nmodel = \"a\"\nspare = 20\n{more}");
            let ammunition = weapon(&text).ammunition.unwrap();
            assert_eq!((ammunition.spare, ammunition.max_spare), (20, most));
        }
    }

    #[test]
    fn mistakes_say_what_to_do() {
        for (file, message, fix) in [
            ("model = \"a\"", "kind", "melee"),
            ("kind = \"melee\"", "model", "models folder"),
            ("kind = \"laser\"\nmodel = \"a\"", "laser", "thrown"),
            (
                "kind = \"bullets\"\nmodel = \"a\"\ncolor = 1",
                "color",
                "pellets",
            ),
            (
                "kind = \"bullets\"\nmodel = \"a\"\npellets = 33",
                "33",
                "1 to 32",
            ),
            (
                "kind = \"bullets\"\nmodel = \"a\"\nspread = nan",
                "NaN",
                "0 to 45",
            ),
            (
                "kind = \"bullets\"\nmodel = \"a\"\nspeed = 5",
                "`speed`",
                "remove",
            ),
            (
                "kind = \"melee\"\nmodel = \"a\"\nmagazine = 5",
                "`magazine`",
                "remove",
            ),
            (
                "kind = \"melee\"\nmodel = \"a\"\nsounds.empty = \"click\"",
                "`sounds.empty`",
                "remove",
            ),
            (
                "kind = \"thrown\"\nmodel = \"a\"\nrange = 5",
                "`range`",
                "remove",
            ),
            (
                "kind = \"thrown\"\nmodel = \"a\"",
                "no damage",
                "an explosion",
            ),
            (
                "kind = \"melee\"\nmodel = \"a\"\ndamage = 0",
                "no damage",
                "raise",
            ),
            (
                "kind = \"thrown\"\nmodel = \"a\"\nbounces = true\n\
                 explosion = { radius = 1, damage = 1 }",
                "bounces",
                "add after",
            ),
            (
                "kind = \"thrown\"\nmodel = \"a\"\nexplosion = { damage = 1 }",
                "radius",
                "metres",
            ),
            (
                "kind = \"bullets\"\nmodel = \"a\"\nspare = 9\nmax_spare = 8",
                "spare is 9",
                "max_spare",
            ),
        ] {
            let error = Weapon::read(file.as_bytes(), 60).unwrap_err();
            assert!(error.message.contains(message), "{file}: {error}");
            let shown = error.fix.unwrap_or_default();
            assert!(shown.contains(fix), "{file}: {shown}");
        }
    }

    #[test]
    fn names_stay_inside_their_folders() {
        for line in [
            "model = \"../a\"",
            "model = \"a\"\nsounds.fire = \"/etc/x\"",
            "model = \"a\"\nactions.fire = \"A b\"",
        ] {
            let error = Weapon::read(format!("kind = \"melee\"\n{line}").as_bytes(), 60);
            let error = error.unwrap_err();
            assert!(error.message.contains("small letters"), "{line}: {error}");
        }
    }
}
