// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player notices of the script of their own item, whatever the server says and when.

use game_client::items::{Confirmed, Items};
use game_shared::protocol::OwnItem;
use item_scripts::{Input, ItemScripts, ItemState, Times, Turn};
use script_api::Languages;
use std::ops::{Deref, DerefMut, Range};
use std::time::Duration;

/// Counts, clicks, waves and kicks every 3 ticks while the key is held, and twice in the
/// ticks of a double click.
const RATTLE: &str = r#"
state("count", 0)
state("ready", 0)

function step(now)
	if pressed("double") then
		play_sound("click", 5)
		play_sound("click", 5)
	end
	if held("rattle") and now >= get("ready") then
		set("count", get("count") + 1)
		set("ready", now + 3)
		play_sound("rattle", 30)
		act("wave")
		kick(get("count"), 0, 0.1)
		tilt(0, get("count"))
		tell("rattled")
	end
end"#;
const DOUBLE: u16 = 1;
const HELD: u16 = 2;

fn scripts() -> ItemScripts {
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let files = vec![("rattle.luau".into(), RATTLE.into())];
    let actions = ["double", "rattle"].map(String::from);
    let long = Duration::from_secs(20);
    let times = Times {
        step: long,
        call: long,
        load: long,
    };
    let languages = registry.slot::<Languages>();
    let (scripts, errors) = ItemScripts::new(files, languages, &actions, times);
    assert!(errors.is_empty(), "{errors:?}");
    scripts
}

/// The item of a player, with what the server said last of it.
struct Player {
    items: Items,
    server: OwnItem,
}

impl Deref for Player {
    type Target = Items;
    fn deref(&self) -> &Items {
        &self.items
    }
}

impl DerefMut for Player {
    fn deref_mut(&mut self) -> &mut Items {
        &mut self.items
    }
}

/// Of a player who took it in tick 100, whose last command was number 0.
fn items() -> Player {
    let scripts = scripts();
    let state = scripts.start("rattle", 101, 0).unwrap();
    let mut items = Items::default();
    items.set_scripts(scripts);
    assert!(items.hold(Some("rattle".into()), 3));
    assert!(!items.hold(Some("rattle".into()), 3));
    let server = OwnItem { state, taking: 3 };
    let mut player = Player { items, server };
    player.answer(0, 0, |_| {});
    player
}

impl Player {
    /// The server says that it has run this command, with this state afterwards. The
    /// commands up to `last` are not confirmed.
    fn answer(&mut self, command: u32, last: u32, change: impl Fn(&mut OwnItem)) {
        change(&mut self.server);
        self.items.confirm(Confirmed {
            tick: self.server.state.tick,
            command,
            item: Some(self.server),
            hands_free: true,
        });
        let commands = (command + 1..=last).map(|number| (number, HELD));
        self.items.run_again(Duration::ZERO, commands);
    }
}

/// The state on a server that has run so many commands, one in each tick.
fn after(commands: u32) -> ItemState {
    let mut scripts = scripts();
    let mut state = scripts.start("rattle", 101, 0).unwrap();
    for i in 1..=commands {
        let input = Input {
            tick: 100 + i,
            held: HELD,
            hands_free: true,
        };
        scripts.step("rattle", &mut state, input);
    }
    state
}

/// Whether it is heard, always along with everything else.
fn rattles(items: &mut Items, number: u32) -> bool {
    let outcome = items.foretell(number, HELD);
    let is_heard = !outcome.sounds.is_empty();
    assert_eq!(outcome.act.is_some(), is_heard);
    assert_eq!(outcome.kick.is_some(), is_heard);
    assert!(outcome.messages.is_empty());
    is_heard
}

/// The commands with which it is heard.
fn heard(items: &mut Items, numbers: Range<u32>) -> Vec<u32> {
    numbers.filter(|number| rattles(items, *number)).collect()
}

fn count(items: &Items) -> f32 {
    items.own().unwrap().1[0].1
}

#[test]
fn a_script_may_also_react_to_a_key_that_was_let_go() {
    let mut items = items();
    assert!(!items.may_react(0));
    assert!(items.may_react(HELD));
    items.foretell(1, HELD);
    assert!(items.may_react(0));
    items.foretell(2, 0);
    assert!(!items.may_react(0));
    items.hold(None, 4);
    assert!(!items.may_react(HELD));
}

#[test]
fn a_new_command_shows_at_once_what_the_item_does() {
    let mut items = items();
    let first = items.foretell(1, HELD);
    assert_eq!(first.sounds[0].distance, 30.0);
    let kick = items.take_kick().unwrap();
    assert_eq!((kick.turn.up, kick.seconds), (1.0, 0.1));
    assert_eq!((items.take_kick(), items.tilt().left), (None, 1.0));
    assert_eq!(heard(&mut items, 2..11), [4, 7, 10]);
    let numbers = vec![("count", 4.0), ("ready", 12.0)];
    assert_eq!(items.own(), Some(("rattle", numbers)));
}

#[test]
fn each_sound_of_the_server_is_heard_once_even_if_it_is_a_little_off() {
    for shift in -2_i32..=5 {
        let mut items = items();
        let ours = heard(&mut items, 10..30);
        assert_eq!(ours.len(), 7);
        assert!(!items.has_sounded(10, "click"));
        for number in ours {
            let theirs = number.checked_add_signed(shift).unwrap();
            assert!(items.has_sounded(theirs, "rattle"), "{shift} {number}");
        }
        assert!(!items.has_sounded(28, "rattle"), "{shift}");
        assert!(!items.has_sounded(100, "rattle"));
    }
}

#[test]
fn the_sounds_of_the_server_can_come_in_any_order() {
    for order in [[5, 8, 11, 14], [14, 11, 8, 5], [8, 14, 5, 11]] {
        for shift in [0, 4] {
            let mut items = items();
            assert_eq!(heard(&mut items, 5..17), [5, 8, 11, 14]);
            for number in order {
                assert!(items.has_sounded(number + shift, "rattle"), "{order:?}");
            }
            assert!(!items.has_sounded(u32::MAX, "rattle"));
            assert!(!items.has_sounded(11, "rattle"));
        }
    }
}

#[test]
fn two_of_the_same_sound_in_a_command_are_two() {
    let mut items = items();
    assert_eq!(items.foretell(1, DOUBLE).sounds.len(), 2);
    assert!(items.has_sounded(1, "click") && items.has_sounded(1, "click"));
    assert!(!items.has_sounded(1, "click"));
}

#[test]
fn a_server_that_agrees_changes_nothing() {
    // However many commands are on their way.
    for behind in [0, 1, 2, 3, 7, 20] {
        let mut items = items();
        let mut all = Vec::new();
        for number in 1..60 {
            all.extend(rattles(&mut items, number).then_some(number));
            if number > behind {
                let state = after(number - behind);
                items.answer(number - behind, number, |item| item.state = state);
            }
        }
        let expected: Vec<u32> = (1..60).step_by(3).collect();
        assert_eq!(all, expected, "{behind}");
        assert_eq!(count(&items), 20.0);
    }
}

#[test]
fn what_the_server_moves_to_a_later_command_is_noticed_once() {
    // The server's time for the item is late by so many ticks, and it has run so many
    // commands.
    for late in 1..=5 {
        for confirmed in 1..=8 {
            let mut items = items();
            assert_eq!(heard(&mut items, 1..9), [1, 4, 7]);
            // All of the delay came after the first command.
            let mut state = after(1);
            state.tick += (confirmed - 1_u32).saturating_sub(late);
            if state.tick >= 104 {
                continue; // It would have rattled again.
            }
            items.answer(confirmed, 8, |item| item.state = state);
            // The second comes this much later, so the third and the fourth do too.
            let second = confirmed + 104 - state.tick;
            let new = heard(&mut items, 9..30);
            let all: Vec<u32> = (second..30).step_by(3).skip(2).collect();
            assert_eq!(new, all, "{late} {confirmed}");
        }
    }
}

#[test]
fn what_the_server_never_did_does_not_silence_a_later_one() {
    let mut items = items();
    assert!(rattles(&mut items, 1));
    items.answer(20, 20, |item| item.state.tick = 120);
    assert!(rattles(&mut items, 21));
    assert!(items.has_sounded(21, "rattle"));
    // The server does it by itself, of which this client knew nothing.
    assert!(!items.has_sounded(30, "rattle"));
}

#[test]
fn what_the_server_did_first_is_not_done_again() {
    let mut items = items();
    // This sound overtook the snapshot that would tell why.
    assert!(!items.has_sounded(1, "rattle"));
    assert!(items.foretell(1, HELD).sounds.is_empty());
    assert!(!items.has_sounded(1, "rattle"));
    // The snapshot was first, so the item is ready again.
    items.answer(5, 5, |item| item.state.tick = 105);
    assert!(!items.has_sounded(5, "rattle"));
    assert!(rattles(&mut items, 6));
}

#[test]
fn it_waits_until_name_and_state_belong_together() {
    let mut items = items();
    assert!(items.hold(Some("rattle".into()), 4));
    items.answer(1, 1, |_| {});
    assert!(!rattles(&mut items, 2));
    assert_eq!((items.own(), items.tilt()), (None, Turn::default()));
    // The commands since then count too, but nobody hears of them so late.
    items.answer(1, 5, |item| item.taking = 4);
    assert_eq!(count(&items), 2.0);
    assert_eq!(heard(&mut items, 6..12), [8, 11]);

    // An item of which this client has no script, and none at all.
    items.hold(Some("lamp".into()), 4);
    items.answer(5, 5, |_| {});
    assert!(!rattles(&mut items, 12));
    assert_eq!(items.own(), Some(("lamp", vec![])));
    items.hold(None, 4);
    items.answer(6, 6, |_| {});
    assert_eq!(items.own(), None);
}
