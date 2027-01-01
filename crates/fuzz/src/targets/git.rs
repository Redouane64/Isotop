// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What `git` prints about the repository of a stranger.

use crate::{Shape, Target};
use git::{MAX_ENTRIES, answers, is_tag};
use std::time::Duration;

const ID: &str = "0123456789012345678901234567890123456789";
/// The files that the last kind of answer is about.
const FILES: &[(&str, u64)] = &[(ID, 3), (ID, 0), (ID, 1)];

/// The first byte says which answer it is.
pub const ANSWERS: Target = Target {
    name: "git",
    readers: &[
        "git::answers::tags",
        "git::answers::entries",
        "git::answers::contents",
        "git::answers::take",
    ],
    shape: Shape::Packet,
    seeds: || {
        let file = format!("100644 blob {ID}       3\t");
        [
            format!("t{ID}\trefs/tags/v1.0.0\n{ID}\trefs/tags/a/b-1+2\n"),
            format!(
                "e{file}a/b.png\0{file}../\u{e9}\n\t\0120000 blob {ID}       1\tc\0\
                 160000 commit {ID}       -\td\0"
            ),
            format!("c{ID} blob 3\na\nb\n{ID} blob 0\n\n{ID} blob 1\nc\n"),
        ]
        .map(String::into_bytes)
        .into()
    },
    max_len: 64 << 10,
    max_memory: 16 << 20,
    max_time: Duration::from_secs(3),
    run,
};

fn run(input: &[u8]) -> bool {
    let Some((kind, answer)) = input.split_first() else {
        return false;
    };
    let result = match kind {
        b't' => answers::tags(answer).map(|tags| {
            assert!(tags.iter().all(|tag| is_tag(tag)));
        }),
        b'e' => answers::entries(answer).map(|entries| {
            assert!(entries.len() <= MAX_ENTRIES);
        }),
        _ => answers::contents(answer, FILES).map(|contents| {
            let sizes = contents.iter().map(|content| content.len() as u64);
            assert!(sizes.eq(FILES.iter().map(|(_, bytes)| *bytes)));
        }),
    };
    if let Err(problem) = &result {
        assert!(!problem.to_string().contains(char::is_control));
    }
    result.is_ok()
}
