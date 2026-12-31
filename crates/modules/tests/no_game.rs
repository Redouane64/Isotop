// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The engine never defines the game. What is a weapon, and what it does, is up to the
//! scripts of a project.

use std::fs;
use std::path::Path;

/// Anywhere in a word, in small letters.
const PARTS: [&str; 9] = [
    "weapon",
    "ammunition",
    "explosion",
    "explode",
    "pistol",
    "shotgun",
    "crowbar",
    "grenade",
    "bullet",
];
/// Whole words, because others contain them.
const WORDS: [&str; 5] = ["gun", "guns", "ammo", "pellet", "pellets"];

/// The folder that older projects have. The engine only says that it is not read.
const OLD_FOLDER: &str = "const NO_LONGER_READ: &str = \"weapons\";";

fn named(text: &str) -> Vec<&'static str> {
    let text = text.replace(OLD_FOLDER, "").to_lowercase();
    let has_word = |word: &&str| {
        let mut words = text.split(|c: char| !c.is_ascii_alphabetic());
        words.any(|found| found == *word)
    };
    let parts = PARTS.into_iter().filter(|part| text.contains(part));
    parts.chain(WORDS.into_iter().filter(has_word)).collect()
}

fn check(folder: &Path) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check(&path);
        } else if path.extension().is_some_and(|ending| ending == "rs") {
            let named = named(&fs::read_to_string(&path).unwrap());
            assert!(named.is_empty(), "{} names {named:?}", path.display());
        }
    }
}

#[test]
fn no_crate_names_a_weapon() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut count = 0;
    for entry in fs::read_dir(crates).unwrap() {
        let folder = entry.unwrap().path();
        // Fuzzing tries projects and saved games, which can name anything.
        if folder.join("src").is_dir() && !folder.ends_with("fuzz") {
            check(&folder.join("src"));
            count += 1;
        }
    }
    assert!(count > 50, "only {count} crates were found");
}

#[test]
fn a_named_weapon_is_found() {
    assert_eq!(named("struct WeaponKind;"), ["weapon"]);
    assert_eq!(named("own_gun: u8"), ["gun"]);
    assert!(named("it has begun").is_empty());
}
