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

    /// See [`ItemScripts::reload`]. Call [`Self::run_again`] afterwards. While only one of
    /// the server and this client has new states, the numbers may stand for others. The
    /// server gives the item anew then, which ends this.
    pub fn reload(&mut self, files: Vec<(String, String)>) -> Vec<script_api::Error> {
        self.scripts.reload(files)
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

    /// Whether the script may react to these actions in the next command, or to one that was
    /// held in the last.
    pub fn may_react(&self, held: u16) -> bool {
        self.name.is_some() && self.own.is_some_and(|own| held | own.state.held != 0)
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

    #[test]
    fn a_flood_of_sounds_is_not_kept() {
        let mut items = Items::default();
        for number in 1..5000 {
            assert!(!items.has_sounded(number, "rattle"));
        }
        assert_eq!(items.noticed.len(), REMEMBERED);
        items.confirm(Confirmed {
            command: 5000,
            ..Confirmed::default()
        });
        assert!(items.noticed.is_empty());
    }
}
