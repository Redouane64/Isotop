// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Packages, which people get from strangers, the content of exported programs, and
//! games from servers.

use crate::{Shape, Target};
use assets::{Folder, Name, Source};
use packages::{Change, Content, MAX_FILE_BYTES, Package, Purpose};
use packages::{build, build_content, build_download};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const SCRIPTS: &[&str] = &["script"];
const SETTINGS: &str = r#"format = 1
name = "a"
version = "1.0.0"
author = "b"
license = "c"
engine = "0.1.0"
start_map = "maps/a.map"
packages = { b = "1.0.0" }
"#;

pub const PACKAGE: Target = Target {
    name: "package",
    readers: &[
        "packages::Package::check",
        "packages::Package::read",
        "packages::archive::Archive::read",
    ],
    shape: Shape::Packet,
    seeds: || {
        let folder = std::env::temp_dir().join(format!("isotope-fuzz-{}", std::process::id()));
        let mut seeds = Vec::new();
        for more in [
            &[][..],
            &["models/a.glb", "scripts/b/c.script", "textures/\u{e9}.png"],
        ] {
            let files = [("isotope.toml", SETTINGS), ("maps/a.map", "")];
            for (name, text) in files
                .into_iter()
                .chain(more.iter().map(|name| (*name, "abc")))
            {
                let path = folder.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            seeds.push(build(&folder, SCRIPTS).unwrap().bytes);
        }
        fs::remove_dir_all(folder).unwrap();
        seeds
    },
    max_len: 64 << 10,
    max_memory: 16 << 20,
    max_time: Duration::from_secs(3),
    run,
};

fn run(input: &[u8]) -> bool {
    let package = match Package::from_bytes(input, SCRIPTS) {
        Ok(package) => package,
        Err(error) => {
            let text = format!("{error}{}", error.fix.as_deref().unwrap_or_default());
            assert!(!text.contains(char::is_control) && text.len() < 10_000);
            return false;
        }
    };
    let _ = package.description.too_new();
    let mut total = 0;
    for (name, size) in package.files() {
        total += size;
        let mut parts = name.as_str().split('/');
        assert!(parts.all(|part| !part.is_empty() && !part.starts_with('.')));
        assert_eq!(package.real_name(name), None);
        if let Ok(bytes) = package.read(name, MAX_FILE_BYTES) {
            assert_eq!(bytes.len() as u64, size);
        }
    }
    assert!(total < input.len() as u64);
    true
}

pub const CONTENT: Target = Target {
    name: "content",
    readers: &[
        "packages::content::Content::check_archive",
        "packages::content::Content::from_bytes",
        "packages::content::Content::credits",
        "packages::content::Section::read_at",
    ],
    shape: Shape::Packet,
    seeds: || {
        with_project("content", |folder| {
            let own = build(folder, SCRIPTS).unwrap().bytes;
            let own = Package::from_bytes(own, SCRIPTS).unwrap();
            let project = Folder::open(folder).unwrap();
            let light = vec![(Name::new("derived/a.asset").unwrap(), b"abc".to_vec())];
            vec![build_content(&project, &own, SCRIPTS, Purpose::Game, light).unwrap()]
        })
    },
    max_len: 64 << 10,
    max_memory: 16 << 20,
    max_time: Duration::from_secs(3),
    run: |input| match Content::from_bytes(input.into(), SCRIPTS) {
        Ok(content) => use_content(content),
        Err(_) => false,
    },
};

pub const DOWNLOAD: Target = Target {
    name: "download",
    readers: &["packages::content::Content::check_archive"],
    shape: Shape::Packet,
    seeds: || {
        with_project("download-seed", |folder| {
            vec![build_download(folder, SCRIPTS).unwrap().bytes]
        })
    },
    max_len: 64 << 10,
    max_memory: 16 << 20,
    max_time: Duration::from_secs(3),
    run: |input| {
        let path = temporary("download");
        fs::write(&path, input).unwrap();
        let opened = Content::open_download(File::open(&path).unwrap(), SCRIPTS);
        let is_accepted = match opened {
            Ok(content) => {
                for (name, _) in content.files() {
                    assert!(!name.as_str().starts_with("derived/"));
                }
                use_content(content)
            }
            Err(error) => {
                assert!(!error.to_string().contains(char::is_control));
                false
            }
        };
        fs::remove_file(path).unwrap();
        is_accepted
    },
};

fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("isotope-{name}-{}", std::process::id()))
}

/// Gives `make` the folder of a project with a package in it.
fn with_project(name: &str, make: impl Fn(&Path) -> Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let folder = temporary(name);
    let write = |name: &str, text: &str| {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let alone = SETTINGS.replace("packages = { b = \"1.0.0\" }\n", "");
    write("b/isotope.toml", &alone.replace("\"a\"", "\"b\""));
    write("b/maps/a.map", "");
    write("a/isotope.toml", &format!("{alone}icon = \"icon.png\"\n"));
    for file in ["maps/a.map", "icon.png", "settings.toml", "LICENSE.md"] {
        write(&format!("a/{file}"), "abc");
    }
    let project = Folder::open(&folder.join("a")).unwrap();
    let package: Arc<[u8]> = build(&folder.join("b"), SCRIPTS).unwrap().bytes.into();
    let open = || Package::from_bytes(package.clone(), SCRIPTS).unwrap();
    let mut change = Change::new(&project).unwrap();
    change.check(open(), &package, SCRIPTS).unwrap();
    change
        .install(&open().description.name, package.clone())
        .unwrap();
    let made = make(&folder.join("a"));
    fs::remove_dir_all(folder).unwrap();
    made
}

fn use_content(content: Content) -> bool {
    let names: Vec<_> = content.files().map(|(name, _)| name.clone()).collect();
    let _ = content.credits();
    if let Ok(project) = content.project(&[]) {
        for name in names {
            let _ = project.files().read(&name, MAX_FILE_BYTES);
        }
        let _ = project.read_scripts(MAX_FILE_BYTES);
    }
    true
}
