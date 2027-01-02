// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which files a package can have.

use assets::Name;
use project::{Error, FOLDERS, ProjectSettings, SettingsFile};
use unicode_normalization::UnicodeNormalization;

use crate::{WithFix, error_in};

/// The endings of the files that the engine reads from this folder. Everything
/// else is refused, above all programs.
fn endings<'a>(folder: &str, script_endings: &'a [&'a str]) -> &'a [&'a str] {
    match folder {
        "maps" => &["map"],
        "groups" => &["group"],
        "materials" | "surfaces" | "menus" | "controls" | "texts" => &["toml"],
        // Text files say what belongs to a model, such as its animations.
        "models" => &["glb", "toml"],
        "textures" => &["png"],
        "sounds" => &["wav"],
        "music" => &["ogg"],
        "scripts" | "item-scripts" | "view-scripts" => script_endings,
        _ => &[],
    }
}

pub fn parse(path: &str) -> Result<Name, Error> {
    Name::new(path).map_err(|error| error_in(path, error))
}

/// Whether the engine reads this file, going by its folder and its ending.
pub fn is_content(path: &str, script_endings: &[&str]) -> bool {
    let (folder, _) = path.split_once('/').unwrap_or_default();
    let file = path.rsplit('/').next().unwrap_or_default();
    let (_, ending) = file.rsplit_once('.').unwrap_or_default();
    let mut allowed = endings(folder, script_endings).iter();
    allowed.any(|allowed| allowed.eq_ignore_ascii_case(ending))
}

pub fn check_kind(name: &Name, script_endings: &[&str]) -> Result<(), Error> {
    let path = name.as_str();
    if path == ProjectSettings::FILE || is_content(path, script_endings) {
        return Ok(());
    }
    let (folder, _) = path.split_once('/').unwrap_or_default();
    if !FOLDERS.contains(&folder) {
        let folders = FOLDERS.join(", ");
        return Err(error_in(path, "is not in a folder that a package can have")
            .fix(format!("use one of {folders}")));
    }
    let endings = endings(folder, script_endings).join(", ");
    let message = "is not a kind of file that the engine reads there";
    Err(error_in(path, message).fix(format!("use a file that ends in {endings}")))
}

/// The same for names that Windows or macOS takes for one. Both ignore case, and
/// macOS also ignores whether `é` is one letter or an `e` with an accent.
pub fn folded(name: &str) -> String {
    // The upper case first, because some lower letters share one.
    let upper = name.nfd().flat_map(char::to_uppercase);
    upper.flat_map(char::to_lowercase).nfd().collect()
}

/// Not every system can have two files with such names, and none can have a file
/// and a folder with the same name.
pub fn check_clashes(names: &[&Name]) -> Result<(), Error> {
    let mut paths: Vec<&str> = names.iter().map(|name| name.as_str()).collect();
    // No name has a zero in it. As the lowest character, it puts everything in a
    // folder next to each other, whatever the case of the folder.
    paths.sort_by_cached_key(|path| folded(path).replace('/', "\0"));
    for pair in paths.windows(2) {
        let (first, second) = (pair[0], pair[1]);
        let mut parts = first.split('/').zip(second.split('/'));
        match parts.find(|(a, b)| a != b) {
            None => return Err(error_in(first, "is a file and a folder")),
            Some((a, b)) if folded(a) == folded(b) => {
                let message = format!(
                    "differs from {second:?} only by upper and lower case, or by how its \
                     accents are stored"
                );
                return Err(error_in(first, message).fix("rename one of them"));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_folder_has_files_that_the_engine_reads() {
        for folder in FOLDERS {
            assert!(!endings(folder, &["script"]).is_empty(), "{folder}");
        }
    }

    #[test]
    fn names_that_some_system_mixes_up_are_found() {
        let check = |names: &[&str]| {
            let names: Vec<_> = names.iter().map(|name| Name::new(name).unwrap()).collect();
            check_clashes(&names.iter().collect::<Vec<_>>())
        };
        for names in [
            ["maps/a.map", "maps/A.map"],
            ["maps/a/b.map", "maps/A/c.map"],
            ["maps/é.map", "maps/É.map"],
            // Two lower letters with the same upper one, which Windows compares.
            ["maps/ς.map", "maps/σ.map"],
            ["maps/ſ.map", "maps/s.map"],
            // For macOS, both are the same name: one letter, or two with an accent.
            ["maps/\u{e9}.map", "maps/e\u{301}.map"],
            ["maps/\u{c9}/a.map", "maps/e\u{301}/b.map"],
            ["maps/\u{1100}\u{1161}.map", "maps/\u{ac00}.map"],
        ] {
            // With names that sort between them if case or `/` count.
            for more in [&[][..], &["maps/B.map", "maps/a b/x.map", "maps/a.b"]] {
                let error = check(&[&names, more].concat()).unwrap_err();
                assert!(error.message.contains("upper and lower case"), "{error}");
            }
        }
        let error = check(&["maps/a", "maps/a.b", "maps/a/b"]).unwrap_err();
        assert_eq!(error.to_string(), "maps/a: is a file and a folder");
        check(&[
            "maps/a.map",
            "maps/ab.map",
            "maps/a b/a.map",
            "models/a.map",
        ])
        .unwrap();
    }
}
