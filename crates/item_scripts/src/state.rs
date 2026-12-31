// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

/// Numbers that a script can keep for each player.
pub const MAX_VALUES: usize = 8;
/// Actions that a project can have, one for each bit.
pub const MAX_ACTIONS: usize = 16;
/// How many ticks an item can catch up on. As many commands can run at once when
/// packets come in bunches.
const MAX_DELAY: u32 = 7;

/// Everything that an item needs to go on: with the same state and the same commands, a
/// script does the same on the server and on the client of the player who holds it.
///
/// [`crate::ItemScripts::start`] makes the first one. Whoever reads one from a packet or a
/// file has to check that its numbers are finite.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemState {
    /// The tick of the first command with the item.
    pub start: u32,
    /// The tick of the last command. See [`next_tick`].
    pub tick: u32,
    /// In the order of [`crate::ItemScripts::state_names`]. The rest is 0.
    pub values: [f32; MAX_VALUES],
    /// How the item is turned in the player's own view, until the script changes it.
    pub tilt: Turn,
    /// The actions that the script saw as held in the command before, one bit for each.
    pub held: u16,
    /// Held since the hands of the player were not free. They count again once they were
    /// let go.
    pub blocked: u16,
}

/// Up and to the left, in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turn {
    pub up: f32,
    pub left: f32,
}

/// What a script learns from one command.
#[derive(Clone, Copy, Debug)]
pub struct Input {
    /// The tick of the server in which it runs the command. The client uses the one it
    /// expects.
    pub tick: u32,
    /// The actions that are held, one bit for each, in the order of the project's list.
    pub held: u16,
    /// Not while the player carries something else, for example. Then no action counts.
    pub hands_free: bool,
}

impl Turn {
    const MOST: f32 = 90.0;

    /// Whether a script could have made it, which also refuses what is not a number.
    pub fn is_possible(self) -> bool {
        [self.up, self.left].iter().all(|v| v.abs() <= Self::MOST)
    }
}

impl ItemState {
    /// Goes on to this command, and returns the actions that the script may see as held.
    pub(crate) fn advance(&mut self, input: Input) -> u16 {
        self.tick = next_tick(self.tick, input.tick);
        self.blocked = match input.hands_free {
            true => self.blocked & input.held,
            false => input.held,
        };
        input.held & !self.blocked
    }

    /// Ticks since the first command with the item. Also 0 if that command came a little
    /// before its tick, which can happen when a client expects the wrong one.
    pub(crate) fn age(&self) -> u32 {
        match self.tick.wrapping_sub(self.start) {
            u32::MAX => 0,
            age => age,
        }
    }
}

/// The tick for the next command of a player, after the one before and in this tick of the
/// server. Every command takes a tick, as for whoever gives it, but the time of the server
/// is the limit. So it doesn't help to send more commands. It never goes back, and is also
/// right when the number of the tick starts again at 0.
fn next_tick(last: u32, now: u32) -> u32 {
    let ahead = now.wrapping_sub(last);
    if ahead > u32::MAX / 2 {
        return last;
    }
    now.wrapping_sub(ahead.saturating_sub(1).min(MAX_DELAY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_takes_a_tick_but_the_server_sets_the_limit() {
        for (last, now, next) in [
            (10, 11, 11),
            (10, 13, 11),
            (10, 18, 11),
            // It was away for longer than it can catch up on.
            (10, 30, 23),
            // More commands than ticks.
            (10, 10, 10),
            (10, 8, 10),
            (u32::MAX, 0, 0),
            (u32::MAX - 1, 3, u32::MAX),
        ] {
            assert_eq!(next_tick(last, now), next, "{last} {now}");
        }
    }
}
