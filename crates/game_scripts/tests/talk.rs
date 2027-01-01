// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts do with what players write, and what they can't do.

mod common;

use common::{LONG, log::logged};
use game_scripts::Times;
use physics_api::PlayerState;
use std::time::Duration;
use world::{
    Channel, EntityId, Listed, Player, PlayerId, PlayerName, Said, Sent, TalkText, Value, Vec3,
    World,
};

/// A world with one entity of this script, and players with these numbers.
fn world(script: &str, players: &[u64]) -> (World, EntityId) {
    let times = Times {
        step: LONG,
        call: LONG,
    };
    let (types, errors) = common::types(&[("chat.luau", script)], times);
    assert!(errors.is_empty(), "{errors:?}");
    let mut world = World::new(types, Duration::from_millis(10));
    set_players(&mut world, players);
    let id = world.create("chat").unwrap();
    (world, id)
}

fn set_players(world: &mut World, players: &[u64]) {
    let state = PlayerState::at(Vec3::ZERO);
    let player = |id: &u64| Player::new(PlayerId::from_bits(*id), state, Vec3::X);
    world.set_players(players.iter().map(player).collect());
    for id in players {
        let name = PlayerName::new(&format!("player {id}")).unwrap();
        let delay = *id as f32;
        world.set_listed(PlayerId::from_bits(*id), Listed { name, delay });
    }
}

fn say(world: &mut World, player: u64, channel: &str, text: &str) {
    world.add_said(Said {
        player: PlayerId::from_bits(player),
        channel: Channel::new(channel).unwrap(),
        text: TalkText::new(text).unwrap(),
    });
}

/// From whom, the text, to whom and the channel.
type Line = (Option<u64>, String, Option<Vec<u64>>, String);

/// What was sent in the next step.
fn sent(world: &mut World) -> Vec<Line> {
    world.step();
    let line = |sent: Sent| {
        let to = sent.to.map(|to| to.iter().map(|id| id.to_bits()).collect());
        (
            sent.from.map(|id| id.to_bits()),
            sent.text.as_str().to_string(),
            to,
            sent.channel.as_str().to_string(),
        )
    };
    world.take_sent().into_iter().map(line).collect()
}

fn line(from: u64, text: &str, to: Option<&[u64]>, channel: &str) -> Line {
    (
        Some(from),
        text.into(),
        to.map(<[_]>::to_vec),
        channel.into(),
    )
}

#[test]
fn the_script_in_the_guide_passes_texts_on() {
    let guide = include_str!("../../../docs/scripts.md").replace("\r\n", "\n");
    let (_, text) = guide
        .split_once("\n## Players who write to each other\n")
        .unwrap();
    let (_, script) = text.split_once("```luau\n").unwrap();
    let (script, _) = script.split_once("```").unwrap();
    let (mut world, _) = world(script, &[1, 2, 3, 4]);
    assert_eq!(sent(&mut world), []);
    let team = |world: &World, player| {
        let columns = world.columns(PlayerId::from_bits(player)).unwrap();
        columns["team"].clone()
    };
    let teams = [1, 2, 3, 4].map(|player| team(&world, player));
    let [red, blue] = ["red", "blue"].map(|team| Value::Text(team.into()));
    assert_eq!(teams, [red.clone(), blue.clone(), red, blue.clone()]);

    say(&mut world, 1, "", "hello");
    say(&mut world, 1, "team", "now");
    say(&mut world, 2, "other", "{name}");
    assert_eq!(
        sent(&mut world),
        [
            line(1, "hello", None, ""),
            line(1, "now", Some(&[1, 3]), "team"),
            line(2, "{name}", None, ""),
        ]
    );
    // Someone else takes the place of one who left, and who is gone hears nothing.
    set_players(&mut world, &[1, 3, 4, 5]);
    world.step();
    assert_eq!(team(&world, 5), blue);
    say(&mut world, 4, "team", "back");
    say(&mut world, 2, "team", "too late");
    let expected = [line(4, "back", Some(&[4, 5]), "team")];
    assert_eq!(sent(&mut world), expected);
}

#[test]
fn a_text_goes_once_to_each_who_is_there() {
    let script = "entity_type('chat', 'x')
        local all = {}
        function started(self) all = players() end
        function said(self, player, channel, text)
            local one, two = all[1], all[2]
            send_text(text, one, { two, one, two })
            send_text(text, one, two, 'a-1')
            send_text(text, one, {})
            send_text('a\\nb\\t ' .. ('x'):rep(300))
            send_text(' \\n')
        end";
    let (mut world, _) = world(script, &[1, 2]);
    world.step();
    say(&mut world, 1, "", "hey");
    let game = (None, format!("a b {}", "x".repeat(196)), None, "".into());
    let expected = [
        line(1, "hey", Some(&[1, 2]), ""),
        line(1, "hey", Some(&[2]), "a-1"),
        line(1, "hey", Some(&[]), ""),
        game.clone(),
    ];
    assert_eq!(sent(&mut world), expected);
    // Nobody is there instead of everyone.
    set_players(&mut world, &[1]);
    say(&mut world, 1, "", "hey");
    let expected = [
        line(1, "hey", Some(&[1]), ""),
        line(1, "hey", Some(&[]), "a-1"),
        line(1, "hey", Some(&[]), ""),
        game.clone(),
    ];
    assert_eq!(sent(&mut world), expected);
    // What someone wrote never looks as if the game said it.
    set_players(&mut world, &[2]);
    say(&mut world, 1, "", "hey");
    assert_eq!(sent(&mut world), [game]);
}

#[test]
fn scripts_know_the_name_and_the_delay_of_who_is_there() {
    let script = "entity_type('chat', 'x')
        state('result', '', 'x')
        local one
        function tick(self)
            one = one or players()[1]
            local ok, name = pcall(player_name, one)
            local _, delay = pcall(player_delay, one)
            set(self, 'result', `{ok} {name} {delay}`)
        end";
    let (mut world, id) = world(script, &[7]);
    world.step();
    assert_eq!(world.get(id, "result"), Ok("true player 7 7".to_string()));
    set_players(&mut world, &[]);
    world.step();
    let result: String = world.get(id, "result").unwrap();
    assert_eq!(result.matches("this player has left").count(), 2);
}

#[test]
fn a_column_can_change_and_go() {
    let script = "entity_type('chat', 'x')
        function said(self, player, channel, text)
            set_column(player, 'points', if text == 'none' then nil else 3)
            set_column(player, 'team', text)
            set_column(player, 'ready', true)
        end";
    let (mut world, _) = world(script, &[1]);
    for (text, count) in [("red", 3), ("none", 2)] {
        say(&mut world, 1, "", text);
        world.step();
        let columns = world.columns(PlayerId::from_bits(1)).unwrap();
        assert_eq!(columns.len(), count, "{columns:?}");
        assert_eq!(columns["team"], Value::Text(text.into()));
    }
}

#[test]
fn wrong_inputs_are_mistakes() {
    for (call, why) in [
        ("send_text('a', nil, 'all')", "`to` must be: player or list"),
        ("send_text('a', nil, { 1 })", "`to` can only have players"),
        (
            "send_text('a', nil, nil, 'My Team')",
            "`channel` needs up to",
        ),
        ("send_text(('a'):rep(1025))", "a text can have 1024 bytes"),
        ("set_column(one, 'Points', 1)", "the name of a column"),
        ("set_column(one, 'a', self)", "can't be in a column"),
        ("set_column(one, 'a', { 1 })", "can't be in a column"),
        ("set_column(one, 'a', vector.zero)", "a column can have"),
        ("set_column(one, 'a', ('x'):rep(33))", "up to 32 bytes"),
    ] {
        let script = format!(
            "entity_type('chat', 'x')
            function tick(self) local one = players()[1] {call} end"
        );
        let (mut world, _) = world(&script, &[1]);
        let log = logged(|| world.step());
        assert!(log.contains(why), "{call}: {log}");
    }
}
