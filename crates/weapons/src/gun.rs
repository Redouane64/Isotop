// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::Weapon;

/// The state of a weapon that a player has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gun {
    /// Rounds in the magazine.
    pub magazine: u16,
    pub spare: u16,
    /// The tick from which it can fire again.
    pub ready: u32,
    /// The tick at which a reload ends.
    pub reloaded: Option<u32>,
    /// Whether the button was let go since it last did something.
    pub released: bool,
}

/// What happens to a weapon in one tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Fired,
    /// It clicks, because there is nothing left to fire or to reload.
    Empty,
    ReloadBegan,
    ReloadEnded,
}

impl Gun {
    /// With all that a player has of it at the start, at this tick.
    pub fn new(weapon: &Weapon, tick: u32) -> Self {
        let ammunition = weapon.ammunition.as_ref();
        Self {
            magazine: ammunition.map_or(0, |a| a.magazine),
            spare: ammunition.map_or(0, |a| a.spare),
            ready: tick,
            reloaded: None,
            released: true,
        }
    }

    /// Goes on to this tick. The player holds the button to fire or the one to
    /// reload, or both.
    pub fn step(
        &mut self,
        weapon: &Weapon,
        tick: u32,
        wants_to_fire: bool,
        wants_to_reload: bool,
    ) -> Option<Event> {
        self.released |= !wants_to_fire;
        if let (Some(ammunition), Some(end)) = (&weapon.ammunition, self.reloaded) {
            if !has_come(end, tick) {
                self.released = !wants_to_fire;
                return None;
            }
            self.reloaded = None;
            let missing = ammunition.magazine.saturating_sub(self.magazine);
            let taken = missing.min(self.spare);
            self.magazine += taken;
            self.spare -= taken;
            return Some(Event::ReloadEnded);
        }

        let fires =
            wants_to_fire && (self.released || weapon.automatic) && has_come(self.ready, tick);
        if let Some(ammunition) = &weapon.ammunition {
            let is_empty = self.magazine == 0;
            let has_room = self.magazine < ammunition.magazine;
            if self.spare > 0 && (wants_to_reload && has_room || fires && is_empty) {
                self.reloaded = Some(tick.wrapping_add(ammunition.reload_ticks));
                self.released = !wants_to_fire;
                return Some(Event::ReloadBegan);
            }
        }
        if !fires {
            return None;
        }
        self.released = false;
        self.ready = tick.wrapping_add(weapon.ticks_between_shots);
        if weapon.ammunition.is_some() {
            match self.magazine.checked_sub(1) {
                Some(left) => self.magazine = left,
                None => return Some(Event::Empty),
            }
        }
        Some(Event::Fired)
    }
}

/// Also right when the number of the tick starts again at 0.
fn has_come(moment: u32, tick: u32) -> bool {
    tick.wrapping_sub(moment) <= u32::MAX / 2
}

#[cfg(test)]
mod tests {
    use super::Event::*;
    use super::*;

    /// Fires every 6 ticks, 3 times, and reloads in 30.
    fn weapon(more: &str) -> Weapon {
        let text = "kind = \"bullets\"\nmodel = \"a\"\nseconds_between_shots = 0.1\n\
                    magazine = 3\nreload_seconds = 0.5\n";
        Weapon::read(format!("{text}{more}").as_bytes(), 60).unwrap()
    }

    /// What happens from tick 0 on, while the button is held where `held` says so.
    fn events(weapon: &Weapon, ticks: u32, held: impl Fn(u32) -> bool) -> Vec<(u32, Event)> {
        let mut gun = Gun::new(weapon, 0);
        let step = |tick| Some((tick, gun.step(weapon, tick, held(tick), false)?));
        (0..ticks).filter_map(step).collect()
    }

    #[test]
    fn holding_the_button_goes_on_only_with_an_automatic_weapon() {
        assert_eq!(events(&weapon(""), 50, |_| true), [(0, Fired)]);
        let automatic = weapon("automatic = true\nspare = 4");
        let all = [
            (0, Fired),
            (6, Fired),
            (12, Fired),
            (18, ReloadBegan),
            (48, ReloadEnded),
            (49, Fired),
            (55, Fired),
            (61, Fired),
            (67, ReloadBegan),
            (97, ReloadEnded),
            (98, Fired),
            (104, Empty),
        ];
        assert_eq!(events(&automatic, 110, |_| true), all);
    }

    #[test]
    fn a_press_that_comes_too_early_counts_if_it_is_held() {
        let weapon = weapon("");
        let found = events(&weapon, 20, |tick| tick != 2);
        assert_eq!(found, [(0, Fired), (6, Fired)]);
        assert_eq!(events(&weapon, 20, |tick| tick % 4 == 0).len(), 3);
        assert_eq!(events(&weapon, 6, |tick| tick % 2 == 0).len(), 1);
    }

    #[test]
    fn an_empty_weapon_clicks_or_reloads_once_for_each_press() {
        let tap = |tick| tick % 10 == 0;
        let shots = [(0, Fired), (10, Fired), (20, Fired)];
        let found = events(&weapon(""), 45, tap);
        assert_eq!(found, [&shots[..], &[(30, Empty), (40, Empty)]].concat());
        // Held from the press that begins the reload until long after its end.
        let found = events(&weapon("spare = 1"), 100, |tick| tick >= 30 || tap(tick));
        let reload = [(30, ReloadBegan), (60, ReloadEnded)];
        assert_eq!(found, [&shots[..], &reload].concat());
    }

    #[test]
    fn reloading_takes_only_what_is_missing() {
        let weapon = weapon("spare = 5");
        let mut gun = Gun::new(&weapon, 0);
        assert_eq!(gun.step(&weapon, 0, false, true), None);
        assert_eq!(gun.step(&weapon, 1, true, false), Some(Fired));
        assert_eq!(gun.step(&weapon, 2, true, true), Some(ReloadBegan));
        for tick in 3..32 {
            assert_eq!(gun.step(&weapon, tick, tick % 2 == 0, true), None);
        }
        assert_eq!((gun.magazine, gun.spare), (2, 5));
        assert_eq!(gun.step(&weapon, 32, false, false), Some(ReloadEnded));
        assert_eq!((gun.magazine, gun.spare), (3, 4));
    }

    #[test]
    fn a_melee_weapon_needs_no_ammunition() {
        let crowbar = Weapon::read(b"kind = \"melee\"\nmodel = \"a\"\nautomatic = true", 60);
        let crowbar = crowbar.unwrap();
        let mut gun = Gun::new(&crowbar, 0);
        let fired = (0..3000).filter(|tick| gun.step(&crowbar, *tick, true, true) == Some(Fired));
        assert_eq!(fired.count(), 100);
    }

    #[test]
    fn it_goes_on_when_the_number_of_the_tick_starts_again() {
        let weapon = weapon("automatic = true");
        let start = u32::MAX - 7;
        let mut gun = Gun::new(&weapon, start);
        let mut fires = |after| gun.step(&weapon, start.wrapping_add(after), true, false);
        let fired: Vec<u32> = (0..15)
            .filter(|after| fires(*after) == Some(Fired))
            .collect();
        assert_eq!(fired, [0, 6, 12]);
    }
}
