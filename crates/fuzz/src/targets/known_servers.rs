// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The file with the servers that a player knows, whose names come from strangers.

use crate::{Shape, Target};
use std::time::Duration;

const ALL: &str = "[[servers]]
address = \"192.0.2.1:27500\"
name = \"Friday night\"
favorite = true

[[servers]]
address = \"example.org:27501\"
favorite = false
joined = 1798770000
";

pub const KNOWN_SERVERS: Target = Target {
    name: "known-servers",
    readers: &["server_list::saved::read"],
    shape: Shape::Text(&[
        "=",
        "[[servers]]",
        "joined",
        "-1",
        "9223372036854775807",
        "{}",
    ]),
    seeds: || vec![ALL.into()],
    max_len: 8192,
    max_memory: 16 << 20,
    max_time: Duration::from_secs(5),
    run: |input| match server_list::read(input) {
        Ok(file) => {
            assert!(file.servers.len() <= 120);
            for server in &file.servers {
                assert!(server.address.len() <= 260 && server.name.len() <= 64);
                assert!(!server.name.contains(char::is_control));
                assert!(server.favorite || server.joined.is_some());
            }
            true
        }
        Err(_) => false,
    },
};
