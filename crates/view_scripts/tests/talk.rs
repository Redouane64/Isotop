// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What view scripts show of other players and of what they wrote.

mod common;
mod people;

use common::{logged, scripts};
use people::{heard, player};
use std::sync::Arc;
use std::time::Duration;
use view_scripts::{Action, Form, Known, Pressed, ViewScripts};
use world::{Channel, HeardText, ListedPlayer};

/// What is written, in the order it was drawn in.
fn texts(scripts: &ViewScripts) -> Vec<&str> {
    let texts = scripts.shapes().filter_map(|shape| match &shape.form {
        Form::Text { text, .. } => Some(text.as_str()),
        Form::Box { .. } => None,
    });
    texts.collect()
}

/// The script number `place` in this part of the guide.
fn from_guide(place: usize) -> ViewScripts {
    let guide = include_str!("../../../docs/view-scripts.md").replace("\r\n", "\n");
    let (_, text) = guide
        .split_once("\n## Chat and a list of players\n")
        .unwrap();
    let code = text.split("```luau\n").nth(place).unwrap();
    scripts(&[code.split_once("```").unwrap().0])
}

fn with_heard(heard: Vec<HeardText>) -> Known {
    Known {
        heard: Arc::new(heard),
        ..Known::default()
    }
}

#[test]
fn the_chat_in_the_guide_shows_the_last_texts_for_a_while() {
    let mut chat = from_guide(1);
    let mut all: Vec<_> = (1..=6)
        .map(|i| heard(Some((1, "Anna")), &format!("text {i}"), i * 1000))
        .collect();
    all[4].channel = Channel::new("team").unwrap();
    all.push(heard(None, "Round 2", 7000));
    let mut shown = |second| {
        chat.run(with_heard(all.clone()), Duration::from_secs(second));
        texts(&chat).join(",")
    };
    assert_eq!(
        shown(8),
        "Round 2,text 6,Anna,text 5,Anna (team),text 4,Anna,text 3,Anna"
    );
    assert_eq!(shown(16), "Round 2,text 6,Anna");
    assert_eq!(shown(18), "");
}

/// A mistake would let the script rest, and nobody could read anything.
#[test]
fn no_text_of_a_stranger_stops_the_chat_in_the_guide() {
    let mut chat = from_guide(1);
    let name = "{\u{1f600}}".repeat(9);
    let hostile = [
        "\u{1f600}".repeat(50),
        "é".repeat(100),
        format!("a{}", "é".repeat(99)),
        "W".repeat(200),
        "{a} {} {{ } % \\n".into(),
    ];
    let all = hostile.map(|text| heard(Some((1, &name)), &text, 0));
    let whole: String = all.iter().rev().map(|heard| heard.text.as_str()).collect();
    let log = logged(|| chat.run(with_heard(all.into()), Duration::ZERO));
    assert_eq!(log, "");
    let mut shown = String::new();
    // Rows are drawn from the last to the first.
    let name = name.chars().take(32).collect::<String>();
    let mut rows = Vec::new();
    for text in texts(&chat) {
        if name.starts_with(text) {
            shown.extend(rows.drain(..).rev());
        } else {
            rows.push(text);
        }
    }
    assert_eq!(shown, whole);
}

#[test]
fn the_list_in_the_guide_shows_everyone_while_the_key_is_held() {
    let mut list = from_guide(2);
    let mut shown = |is_held, second| {
        let pressed = Pressed {
            is_held,
            was_pressed: false,
        };
        let action = Action {
            key: None,
            own: Some(pressed),
        };
        let players = vec![
            ListedPlayer {
                columns: [("points".into(), 7.0.into())].into(),
                ..player(1, "Anna")
            },
            ListedPlayer {
                is_you: true,
                delay: None,
                ..player(4, "Ben")
            },
        ];
        let known = Known {
            players: Arc::new(players),
            actions: [("players".into(), action)].into(),
            ..Known::default()
        };
        let log = logged(|| list.run(known, Duration::from_secs(second)));
        assert_eq!(log, "");
        texts(&list).join(",")
    };
    assert_eq!(shown(false, 0), "");
    assert_eq!(shown(true, 1), "Anna,7,250 ms,Ben,0");
}

#[test]
fn nothing_is_known_of_who_has_left() {
    let mut scripts = scripts(&["function draw()
        for _, n in { 2, 1.5, -1, 1e300 } do
            assert(player_name(n) == nil and player_delay(n) == nil)
            assert(player_column(n, 'a') == nil and is_muted(n) == false)
        end
        assert(own_number() == nil and player_column(1, 'a') == nil)
        assert(heard_text(3) == nil and heard_text(1e300) == nil)
        local text, from, name, channel, seconds = heard_text(1)
        draw_text('top', `{text} {from} {name} {channel == ''} {seconds}`)
        text, from, name, channel, seconds = heard_text(2)
        draw_text('top', `{text} {from} {name} {channel == ''} {seconds}`)
    end"]);
    let known = Known {
        players: Arc::new(vec![player(1, "Anna")]),
        // One of them by a clock that is ahead.
        heard: Arc::new(vec![
            heard(Some((2, "Ben")), "bye", 500),
            heard(None, "hi", 2000),
        ]),
        ..Known::default()
    };
    let log = logged(|| scripts.run(known, Duration::from_secs(1)));
    assert_eq!(log, "");
    assert_eq!(texts(&scripts), ["hi nil nil true 0", "bye 2 Ben true 0.5"]);
}

#[test]
fn places_count_from_one() {
    for place in ["0", "-1", "1.5"] {
        let mut scripts = scripts(&[&format!("function draw() heard_text({place}) end")]);
        let log = logged(|| scripts.run(Known::default(), Duration::ZERO));
        assert!(log.contains("a whole number from 1"), "{place}: {log}");
    }
}
