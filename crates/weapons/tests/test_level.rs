// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The sample weapons in `examples/test-level`.

use game_shared::TICKS_PER_SECOND;
use std::fs;
use std::path::Path;
use weapons::{Attack, Weapon};

#[test]
fn the_sample_weapons_have_all_that_they_name() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/test-level");
    let animations = fs::read_to_string(folder.join("models/player.animations.toml")).unwrap();
    let read = |name: &str| {
        let file = fs::read(folder.join(format!("weapons/{name}.toml"))).unwrap();
        let weapon =
            Weapon::read(&file, TICKS_PER_SECOND).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(weapon.model.name(), name);
        assert!(folder.join(format!("models/{name}.glb")).is_file());

        let (sounds, actions) = (&weapon.sounds, &weapon.actions);
        assert!(sounds.fire.is_some() && actions.fire.is_some(), "{name}");
        for sound in [&sounds.fire, &sounds.empty, &sounds.reload]
            .into_iter()
            .flatten()
        {
            assert!(
                folder.join(format!("sounds/{sound}.wav")).is_file(),
                "{sound}"
            );
        }
        for action in [&actions.fire, &actions.reload].into_iter().flatten() {
            assert!(
                animations.contains(&format!("[actions.{action}]")),
                "{action}"
            );
        }
        weapon.attack
    };
    assert!(matches!(read("pistol"), Attack::Bullets { pellets: 1, .. }));
    assert!(matches!(
        read("shotgun"),
        Attack::Bullets { pellets: 2.., .. }
    ));
    assert!(matches!(read("crowbar"), Attack::Melee { .. }));
    let Attack::Thrown(grenade) = read("grenade") else {
        panic!("a grenade is thrown");
    };
    assert!(grenade.bounces && grenade.explosion.unwrap().after_ticks.is_some());
}
