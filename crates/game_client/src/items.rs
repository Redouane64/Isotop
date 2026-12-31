// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The script of the player's own item, before the server has run the commands.
//!
//! It is the same script as on the server, so its sounds come with the key. With each
//! snapshot, it goes back to the server's state and runs again for the commands that the
//! server has not confirmed. What the player has already noticed is remembered, so that
//! they don't notice it again: not when the server tells of it, and not when it now belongs
//! to a later command.

use game_shared::protocol::OwnItem;
use item_scripts::{Act, Input, ItemScripts, Kick, Outcome, Turn};
use std::collections::VecDeque;
use std::time::Duration;

/// How many commands the server can be off with something and still mean the same. It
/// gives time to an item by its own clock, which differs a little after lost packets.
pub const SAME: u32 = 8;
/// What belongs to commands that were confirmed so many commands ago is forgotten. The
/// server's sounds come later than its snapshots if packets got lost.
const KEPT: u32 = 64;
/// More than any script does in the commands that can wait for the server.
const REMEMBERED: usize = 1024;

#[derive(Default)]
pub struct Items {
    scripts: ItemScripts,
    /// What the player holds, and which `OwnItem::taking` it belongs to.
    name: Option<String>,
    taking: u8,
    server: Confirmed,
    /// After the last command, if the name is known.
    own: Option<OwnItem>,
    /// The tick in which the server runs that command, as expected.
    tick: u32,
    /// Oldest first.
    noticed: VecDeque<Noticed>,
    kick: Option<Kick>,
}

/// What the server said last.
#[derive(Clone, Copy, Default)]
pub struct Confirmed {
    pub tick: u32,
    /// The last command of this player that it had run.
    pub command: u32,
    /// The item after that command.
    pub item: Option<OwnItem>,
    pub hands_free: bool,
}

/// Something that a script did and that the player noticed.
struct Noticed {
    effect: Effect,
    command: u32,
    /// The time of the item then.
    tick: u32,
    taking: u8,
    /// Whether the script did it here. Otherwise the server told of a sound first.
    is_foretold: bool,
    /// Whether the script still does it when it runs again from the server's state.
    is_expected: bool,
    /// The command with which the server told of this sound.
    told: Option<u32>,
}

#[derive(PartialEq)]
enum Effect {
    Sound(String),
    Act(Act),
    Kick,
}

impl Items {
    /// They need the actions of the server, in the same order.
    pub fn set_scripts(&mut self, scripts: ItemScripts) {
        self.scripts = scripts;
    }

    /// The server says what the player holds. Returns whether that is new, so that the
    /// script has to [run again](Self::run_again).
    pub fn hold(&mut self, name: Option<String>, taking: u8) -> bool {
        let is_new = (&self.name, self.taking) != (&name, taking);
        (self.name, self.taking) = (name, taking);
        is_new
    }

    /// Call [`Self::run_again`] afterwards.
    pub fn confirm(&mut self, server: Confirmed) {
        self.server = server;
        self.noticed.retain(|noticed| {
            let is_open = noticed.command > server.command;
            is_open || noticed.is_foretold && noticed.command + KEPT > server.command
        });
    }

    /// Goes back to what the server said last, and on by the commands since then: their
    /// numbers, and the actions that were held. The player notices nothing of it.
    pub fn run_again(&mut self, now: Duration, commands: impl Iterator<Item = (u32, u16)>) {
        self.tick = self.server.tick;
        let is_known = |own: &OwnItem| self.name.is_some() && own.taking == self.taking;
        self.own = self.server.item.filter(is_known);
        for noticed in &mut self.noticed {
            noticed.is_expected &= noticed.command <= self.server.command;
        }
        self.scripts.begin(now);
        for (number, actions) in commands {
            let outcome = self.step(actions);
            for effect in effects(&outcome) {
                self.find(number, &effect);
            }
        }
    }

    /// Call it once before new commands.
    pub fn begin(&mut self, now: Duration) {
        self.scripts.begin(now);
    }

    /// Goes on by a new command, and returns what the player notices of it now.
    pub fn foretell(&mut self, number: u32, actions: u16) -> Outcome {
        let mut outcome = self.step(actions);
        outcome.messages.clear();
        (outcome.sounds).retain(|sound| self.is_new(number, Effect::Sound(sound.name.clone())));
        (outcome.act).take_if(|act| !self.is_new(number, Effect::Act(act.clone())));
        (outcome.kick).take_if(|_| !self.is_new(number, Effect::Kick));
        self.kick = outcome.kick.or(self.kick);
        outcome
    }

    fn step(&mut self, actions: u16) -> Outcome {
        self.tick = self.tick.wrapping_add(1);
        let (Some(name), Some(own)) = (&self.name, &mut self.own) else {
            return Outcome::default();
        };
        let input = Input {
            tick: self.tick,
            held: actions,
            hands_free: self.server.hands_free,
        };
        self.scripts.step(name, &mut own.state, input)
    }

    /// Whether the player has not noticed yet what the script does with a new command.
    fn is_new(&mut self, number: u32, effect: Effect) -> bool {
        let is_new = !self.find(number, &effect);
        if is_new {
            let tick = self.own.map_or(0, |own| own.state.tick);
            self.remember(Noticed {
                effect,
                command: number,
                tick,
                taking: self.taking,
                is_foretold: true,
                is_expected: true,
                told: None,
            });
        }
        is_new
    }

    /// Whether the player has already noticed what the script does with a command, which
    /// the server hasn't confirmed. If so, it belongs to that command from now on.
    ///
    /// An item can do the same every few commands. So what the script still does with
    /// another command is never the one.
    fn find(&mut self, number: u32, effect: &Effect) -> bool {
        let tick = self.own.map_or(0, |own| own.state.tick);
        let confirmed = self.server.command;
        let same = self.noticed.iter_mut().filter(|noticed| {
            let is_free = match noticed.told {
                Some(_) => !noticed.is_foretold,
                // The server has run that command, but it was not yet time for this.
                None if noticed.is_expected => noticed.command <= confirmed && noticed.tick == tick,
                None => true,
            };
            is_free
                && noticed.taking == self.taking
                && noticed.effect == *effect
                && noticed.command.abs_diff(number) < SAME
        });
        // Scripts wait for a time, or for a key, which comes with a command.
        let best = same.min_by_key(|noticed| {
            let (at, during) = (noticed.tick, noticed.command);
            (at != tick, during != number, during)
        });
        let Some(noticed) = best else {
            return false;
        };
        (noticed.command, noticed.tick) = (number, tick);
        (noticed.is_foretold, noticed.is_expected) = (true, true);
        true
    }

    /// Whether the player has already heard what the server says they caused with a
    /// command. Each sound counts once.
    pub fn has_sounded(&mut self, command: u32, sound: &str) -> bool {
        let effect = Effect::Sound(sound.into());
        let ours = self.noticed.iter_mut();
        let ours = ours.filter(|noticed| noticed.is_foretold && noticed.effect == effect);
        let mut ours: Vec<_> = ours.collect();
        ours.sort_by_key(|noticed| noticed.command);
        // The server tells of the same sound many times, in any order, and can be late with
        // all of them. So all are matched anew, the oldest first: with the nearest for each,
        // one could be left over.
        let mut told: Vec<u32> = ours.iter().filter_map(|noticed| noticed.told).collect();
        told.push(command);
        told.sort();
        let mut free = 0..ours.len();
        let matching = told.iter().map(|told| {
            let own = free.find(|i| ours[*i].command.saturating_add(SAME) > *told)?;
            (ours[own].command < told.saturating_add(SAME)).then_some((own, *told))
        });
        if let Some(matching) = matching.collect::<Option<Vec<_>>>() {
            ours.iter_mut().for_each(|noticed| noticed.told = None);
            for (own, command) in matching {
                ours[own].told = Some(command);
            }
            return true;
        }
        if command > self.server.command {
            self.remember(Noticed {
                effect,
                command,
                tick: 0,
                taking: self.taking,
                is_foretold: false,
                is_expected: true,
                told: Some(command),
            });
        }
        false
    }

    fn remember(&mut self, noticed: Noticed) {
        if self.noticed.len() == REMEMBERED {
            self.noticed.pop_front();
        }
        self.noticed.push_back(noticed);
    }

    /// The item with a script that the player holds, and its numbers after the last
    /// command. There are none if this client doesn't have the script.
    pub fn own(&self) -> Option<(&str, Vec<(&str, f32)>)> {
        let (name, own) = (self.name.as_deref()?, self.own?);
        let names = self.scripts.state_names(name).iter().map(String::as_str);
        Some((name, names.zip(own.state.values).collect()))
    }

    /// How the item is turned until the script changes it.
    pub fn tilt(&self) -> Turn {
        self.own.map_or(Turn::default(), |own| own.state.tilt)
    }

    /// The last kick since the last call.
    pub fn take_kick(&mut self) -> Option<Kick> {
        self.kick.take()
    }
}

fn effects(outcome: &Outcome) -> impl Iterator<Item = Effect> {
    let sounds = outcome.sounds.iter();
    let sounds = sounds.map(|sound| Effect::Sound(sound.name.clone()));
    let act = outcome.act.clone().map(Effect::Act);
    sounds.chain(act).chain(outcome.kick.map(|_| Effect::Kick))
}

#[cfg(test)]
mod tests {
    use super::*;
    use item_scripts::Times;
    use script_api::Languages;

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

    /// Of a player who took it in tick 100, whose last command was number 0.
    fn items() -> Items {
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
        let state = scripts.start("rattle", 101, 0).unwrap();
        let mut items = Items::default();
        items.set_scripts(scripts);
        assert!(items.hold(Some("rattle".into()), 3));
        assert!(!items.hold(Some("rattle".into()), 3));
        items.confirm(Confirmed {
            tick: 100,
            command: 0,
            item: Some(OwnItem { state, taking: 3 }),
            hands_free: true,
        });
        items.run_again(Duration::ZERO, [].into_iter());
        items
    }

    impl Items {
        /// The server says that it has run this command, with this state afterwards. The
        /// commands up to `last` are not confirmed.
        fn answer(&mut self, command: u32, last: u32, state: impl Fn(&mut OwnItem)) {
            let mut item = self.server.item.unwrap();
            state(&mut item);
            self.confirm(Confirmed {
                tick: item.state.tick,
                command,
                item: Some(item),
                hands_free: true,
            });
            let commands = (command + 1..=last).map(|number| (number, HELD));
            self.run_again(Duration::ZERO, commands);
        }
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
    fn heard(items: &mut Items, numbers: std::ops::Range<u32>) -> Vec<u32> {
        numbers.filter(|number| rattles(items, *number)).collect()
    }

    fn count(items: &Items) -> f32 {
        items.own().unwrap().1[0].1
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
            let mut shadow = self::items();
            let mut all = Vec::new();
            for number in 1..60 {
                all.extend(rattles(&mut items, number).then_some(number));
                if number > behind {
                    shadow.foretell(number - behind, HELD);
                    let own = shadow.own.unwrap();
                    items.answer(number - behind, number, |item| *item = own);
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
                let mut server = self::items();
                for _ in 1..=confirmed {
                    server.foretell(1, HELD);
                }
                // All of the delay came after the first command.
                let mut own = server.own.unwrap();
                own.state.values = [1.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
                own.state.tick = 101 + (confirmed - 1_u32).saturating_sub(late);
                if own.state.tick >= 104 {
                    continue; // It would have rattled again.
                }
                items.answer(confirmed, 8, |item| *item = own);
                // The second comes this much later, so the third and the fourth do too.
                let second = confirmed + 104 - own.state.tick;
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

    #[test]
    fn a_flood_of_sounds_is_not_kept() {
        let mut items = items();
        for number in 1..5000 {
            items.has_sounded(number, "rattle");
        }
        assert_eq!(items.noticed.len(), REMEMBERED);
        items.answer(5000, 5000, |_| {});
        assert!(items.noticed.is_empty());
    }
}
