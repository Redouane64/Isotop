// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Packages, which people get from strangers.

use crate::{Shape, Target};
use assets::Source;
use packages::{MAX_FILE_BYTES, Package, build};
use std::fs;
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
    readers: &["packages::read_file"],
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
