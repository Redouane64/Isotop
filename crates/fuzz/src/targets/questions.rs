// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What servers and those who look for one say to each other without a connection.

use crate::{Shape, Target};
use game_shared::about::{About, MAX_TEXT};
use game_shared::protocol::VERSION;
use net_api::MAX_DATAGRAM;
use net_api::ask::{MAX_ABOUT, QUESTION_SIZE, answer, question, read_answer, read_question};
use std::time::Duration;

const MAX_MEMORY: usize = 64 << 10;
const MAX_TIME: Duration = Duration::from_secs(5);

pub const QUESTIONS: Target = Target {
    name: "questions",
    readers: &["net_api::ask::read_answer", "net_api::ask::read_question"],
    shape: Shape::Packet,
    seeds: || {
        vec![
            question(7),
            answer(7, &[]),
            answer(7, &[1; MAX_ABOUT]),
            answer(7, &about().encode()),
        ]
    },
    max_len: MAX_DATAGRAM,
    max_memory: MAX_MEMORY,
    max_time: MAX_TIME,
    run: |input| {
        if let Some(number) = read_question(input) {
            assert_eq!(read_question(&question(number)), Some(number));
            assert_eq!(read_answer(input), None);
            return true;
        }
        let Some((number, about)) = read_answer(input) else {
            return false;
        };
        assert!(input.len() <= QUESTION_SIZE);
        assert_eq!(answer(number, about), input);
        true
    },
};

pub const ABOUT: Target = Target {
    name: "about",
    readers: &["game_shared::about::About::decode"],
    shape: Shape::Packet,
    seeds: || {
        let empty = About {
            name: String::new(),
            has_password: false,
            ..about()
        };
        vec![about().encode(), empty.encode()]
    },
    max_len: MAX_DATAGRAM,
    max_memory: MAX_MEMORY,
    max_time: MAX_TIME,
    run: |input| {
        let Some(about) = About::decode(input) else {
            return false;
        };
        for text in [&about.game, &about.name, &about.map] {
            assert!(text.len() <= MAX_TEXT && !text.contains(char::is_control));
        }
        assert!(about.players <= about.places);
        let encoded = about.encode();
        assert!(encoded.len() <= MAX_ABOUT);
        assert_eq!(About::decode(&encoded), Some(about));
        true
    },
};

fn about() -> About {
    About {
        version: VERSION,
        game: "Hill race".into(),
        name: "é".repeat(MAX_TEXT / 2),
        map: "maps/hill.map".into(),
        players: 3,
        places: 16,
        has_password: true,
    }
}
