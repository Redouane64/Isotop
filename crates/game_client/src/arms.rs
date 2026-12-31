// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The player's own weapon, before the server has run the commands.
//!
//! The same rules run here as on the server, so a shot is heard with the click. What the
//! server then says about it is only for those cases in which it decided something else.

use game_shared::protocol::OwnGun;
use physics_api::Command;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use weapons::{Event, Signs, Weapon};

/// How many commands the server can be off with something and still mean the same. It
/// gives time to a weapon by its own clock, which differs a little after lost packets.
pub const SAME: u32 = 8;
/// Far more than wait for the server at once.
const REMEMBERED: usize = 64;

pub struct Arms {
    known: Arc<BTreeMap<String, Weapon>>,
    /// The name, and which `OwnGun::arming` it belongs to.
    pub weapon: Option<(String, u8)>,
    /// After the last command, or after the last one that the server ran if the weapon is
    /// not known.
    pub gun: Option<OwnGun>,
    /// The tick in which the server runs that command, as expected.
    tick: u32,
    carries: bool,
    /// What was noticed before the server said so, oldest first.
    foretold: VecDeque<Foretold>,
}

struct Foretold {
    command: u32,
    event: Event,
    arming: u8,
    sound: Option<String>,
    /// The server has said so too.
    confirmed: bool,
}

impl Arms {
    pub fn new(known: Arc<BTreeMap<String, Weapon>>) -> Self {
        Self {
            known,
            weapon: None,
            gun: None,
            tick: 0,
            carries: false,
            foretold: VecDeque::new(),
        }
    }

    pub fn name(&self) -> Option<&str> {
        self.weapon.as_ref().map(|(name, _)| name.as_str())
    }

    /// The weapon and its state, once both are known.
    pub fn armed(&self) -> Option<(&Weapon, &OwnGun)> {
        let (name, arming) = self.weapon.as_ref()?;
        let gun = self.gun.as_ref().filter(|gun| gun.arming == *arming)?;
        Some((self.known.get(name)?, gun))
    }

    /// Goes back to what the server knew in this tick.
    pub fn confirm(&mut self, tick: u32, gun: Option<OwnGun>, carries: bool) {
        self.tick = tick;
        self.gun = gun;
        self.carries = carries;
    }

    /// Goes on by one command.
    pub fn step(&mut self, command: &Command) -> Option<Event> {
        self.tick = self.tick.wrapping_add(1);
        let (name, arming) = self.weapon.as_ref()?;
        let gun = self.gun.as_mut().filter(|gun| gun.arming == *arming)?;
        let weapon = self.known.get(name)?;
        gun.step(weapon, self.tick, command, self.carries)
    }

    /// Goes on by a new command, and says what the player notices of it now.
    pub fn foretell(&mut self, number: u32, command: &Command) -> Option<Signs<'_>> {
        let event = self.step(command)?;
        let (name, arming) = self.weapon.as_ref()?;
        let weapon = self.known.get(name)?;
        let signs = weapon.signs(event);
        // This soon after the last one, it can only be the same, which the server has
        // moved to a later command.
        let again = match event {
            Event::Fired | Event::Empty => weapon.ticks_between_shots,
            Event::ReloadBegan => SAME,
            Event::ReloadEnded => return None,
        };
        let same = self.foretold.iter_mut().rev().find(|last| {
            (last.event, last.arming) == (event, *arming)
                && number - last.command < again.min(SAME)
                && !last.confirmed
        });
        if let Some(same) = same {
            same.command = number;
            return None;
        }
        if self.foretold.len() == REMEMBERED {
            self.foretold.pop_front();
        }
        self.foretold.push_back(Foretold {
            command: number,
            event,
            arming: *arming,
            sound: signs.sound.map(Into::into),
            confirmed: false,
        });
        Some(signs)
    }

    /// Whether the player has already heard what the server says they caused with a
    /// command. Each sound counts once.
    pub fn has_sounded(&mut self, command: u32, sound: &str) -> bool {
        let off = |foretold: &Foretold| foretold.command.abs_diff(command);
        let same = self.foretold.iter_mut().filter(|foretold| {
            !foretold.confirmed && foretold.sound.as_deref() == Some(sound) && off(foretold) < SAME
        });
        let nearest = same.min_by_key(|foretold| off(foretold));
        nearest.map(|foretold| foretold.confirmed = true).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weapons::Gun;

    const FIRE: Command = Command {
        forward: 0,
        side: 0,
        yaw: 0.0,
        pitch: 0.0,
        jump: false,
        duck: false,
        use_key: false,
        fire: true,
        reload: false,
    };

    /// With a weapon that fires every `every` ticks while the button is held.
    fn arms(every: u32) -> Arms {
        let text = "kind = \"bullets\"\nmodel = \"a\"\nautomatic = true\nsounds.fire = \"shot\"";
        let mut rifle = Weapon::read(text.as_bytes(), 60).unwrap();
        rifle.ticks_between_shots = every;
        let gun = OwnGun {
            gun: Gun::new(&rifle, 100),
            tick: 100,
            player: 0,
            arming: 3,
            threw: false,
        };
        let mut arms = Arms::new(Arc::new([("rifle".into(), rifle)].into()));
        arms.weapon = Some(("rifle".into(), 3));
        arms.confirm(100, Some(gun), false);
        arms
    }

    fn fires(arms: &mut Arms, number: u32) -> bool {
        arms.foretell(number, &FIRE).is_some()
    }

    #[test]
    fn the_server_can_confirm_a_shot_a_little_later_but_only_once() {
        let mut arms = arms(6);
        let shots: Vec<u32> = (1..14).filter(|n| fires(&mut arms, *n)).collect();
        assert_eq!(shots, [1, 7, 13]);
        assert!(!arms.has_sounded(7, "click"));
        for command in [2, 8, 14] {
            assert!(arms.has_sounded(command, "shot"));
        }
        assert!(!arms.has_sounded(14, "shot"));
        assert!(!arms.has_sounded(100, "shot"));
    }

    #[test]
    fn a_shot_that_never_was_does_not_silence_a_later_one() {
        let mut arms = arms(6);
        let before = arms.gun;
        assert!(fires(&mut arms, 1));
        arms.confirm(120, before, false);
        assert!(fires(&mut arms, 21));
        assert!(arms.has_sounded(21, "shot"));
        // The server fires by itself, of which the client knew nothing.
        assert!(!arms.has_sounded(30, "shot"));
    }

    #[test]
    fn a_shot_that_the_server_moves_to_a_later_command_is_heard_once() {
        let mut arms = arms(6);
        assert!(fires(&mut arms, 1));
        let mut gun = arms.gun.unwrap();
        gun.gun = Gun::new(&arms.known["rifle"], gun.tick + 2);
        arms.confirm(101, Some(gun), false);
        assert!(!fires(&mut arms, 2) && !fires(&mut arms, 3));
        assert_eq!(arms.gun.unwrap().gun.magazine, 9);
        assert!(arms.has_sounded(3, "shot"));
        let next = (4..14).find(|number| fires(&mut arms, *number));
        assert_eq!(next, Some(9));
    }

    #[test]
    fn nothing_is_foretold_of_a_weapon_that_is_not_known_or_not_the_one() {
        let mut arms = arms(6);
        arms.weapon = Some(("rifle".into(), 2));
        assert!(!fires(&mut arms, 1));
        arms.weapon = Some(("laser".into(), 3));
        assert!(!fires(&mut arms, 1));
        assert_eq!(arms.gun.unwrap().gun.magazine, 10);
    }
}
