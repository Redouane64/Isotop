// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Ready-made programs, which people may get from anywhere.

#[path = "../../../programs/tests/samples/mod.rs"]
mod samples;

use crate::{Shape, Target};
use assets::{Asset, Texture};
use programs::{Look, System, attach, inspect};
use project::{FolderName, Line, Version};
use std::time::Duration;

pub const PROGRAM: Target = Target {
    name: "program",
    readers: &[
        "programs::inspect",
        "programs::attach",
        "programs::bytes::array",
        "programs::bytes::has",
        "programs::bytes::put",
        "programs::bytes::u16_at",
        "programs::bytes::u32_at",
        "programs::bytes::u64_at",
        "programs::linux::check",
        "programs::macos::bundle",
        "programs::macos::check",
        "programs::marker::append",
        "programs::marker::find",
        "programs::marker::is_same",
        "programs::marker::point_to",
        "programs::resources::read",
        "programs::windows::check",
        "programs::windows::dress",
    ],
    shape: Shape::Packet,
    seeds: || {
        let mut seeds = [samples::WINDOWS, samples::LINUX, samples::MACOS]
            .map(|system| samples::program(1, system))
            .to_vec();
        seeds.push(samples::with_resources());
        seeds
    },
    max_len: 4096,
    max_memory: 4 << 20,
    max_time: Duration::from_secs(3),
    run,
};

fn run(input: &[u8]) -> bool {
    let Ok(program) = inspect(input) else {
        return false;
    };
    assert!(!program.engine.contains(char::is_control));
    let icon = Texture::placeholder();
    let look = Look {
        file: &FolderName::new("game").unwrap(),
        title: &Line::new("Game").unwrap(),
        version: &Version::new("1.0.0").unwrap(),
        author: &Line::new("Somebody").unwrap(),
        icon: Some(&icon),
    };
    let Ok(files) = attach(input, b"content", &look) else {
        return false;
    };
    let changed = files.iter().find(|file| file.executable).unwrap();
    if program.system == System::MacOs {
        assert_eq!(changed.bytes, input);
    } else {
        assert!(changed.bytes.ends_with(b"content"));
        let error = inspect(&changed.bytes).unwrap_err();
        assert!(error.message.contains("already"), "{error}");
    }
    true
}
