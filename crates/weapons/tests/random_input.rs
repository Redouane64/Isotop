// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Weapons in the hands of someone who presses anything at any time.

use game_shared::TICKS_PER_SECOND;
use weapons::{Event, Gun, Weapon};

struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        // Xorshift, unlike the generator of the crate itself.
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) % end
    }
}

#[test]
fn nobody_fires_faster_or_more_than_the_weapon_allows() {
    let mut random = Random(1);
    let (mut shots, mut emptied, mut reloads) = (0, 0, 0);
    for round in 0..2000 {
        let text = format!(
            "kind = \"bullets\"\nmodel = \"a\"\nautomatic = {}\nseconds_between_shots = {}\n\
             magazine = {}\nspare = {}\nreload_seconds = {}",
            random.below(2) == 0,
            0.05 + random.below(30) as f64 / 100.0,
            1 + random.below(8),
            random.below(20),
            0.1 + random.below(50) as f64 / 100.0,
        );
        let weapon = Weapon::read(text.as_bytes(), TICKS_PER_SECOND).unwrap();
        let ammunition = weapon.ammunition.clone().unwrap();
        // Some near the end of the numbers for ticks.
        let mut tick = 0u32.wrapping_sub(random.below(1000) as u32);
        let mut gun = Gun::new(&weapon, tick);
        let total = u32::from(ammunition.magazine) + u32::from(ammunition.spare);
        // How often each button changes.
        let changes = [1 + random.below(20), 1 + random.below(100)];
        let mut buttons = [false; 2];
        let mut fired = 0;
        let mut last_shot = None;
        let mut reload_began: Option<u32> = None;
        for _ in 0..1000 {
            for (button, change) in buttons.iter_mut().zip(changes) {
                *button ^= random.below(change) == 0;
            }
            // Packets can be lost or come twice.
            tick = tick.wrapping_add([0, 1, 1, 1, 1, 1, 1, 5][random.below(8) as usize]);
            let event = gun.step(&weapon, tick, buttons[0], buttons[1]);
            let context = format!("round {round}, tick {tick}:\n{text}\n{gun:?}");
            match event {
                Some(Event::Fired) => {
                    assert!(buttons[0] && reload_began.is_none(), "{context}");
                    if let Some(last) = last_shot.replace(tick) {
                        let since = tick.wrapping_sub(last);
                        assert!(since >= weapon.ticks_between_shots, "{context}");
                    }
                    fired += 1;
                }
                Some(Event::Empty) => {
                    assert!(fired == total, "{context}");
                    emptied += 1;
                }
                Some(Event::ReloadBegan) => {
                    assert_eq!(reload_began.replace(tick), None, "{context}");
                }
                Some(Event::ReloadEnded) => {
                    let took = tick.wrapping_sub(reload_began.take().unwrap());
                    assert!(took >= ammunition.reload_ticks, "{context}");
                    reloads += 1;
                }
                None => {}
            }
            let left = u32::from(gun.magazine) + u32::from(gun.spare);
            assert_eq!(fired + left, total, "{context}");
            assert!(gun.magazine <= ammunition.magazine, "{context}");
        }
        shots += fired;
    }
    // Otherwise it would have checked nothing.
    assert!(shots > 10_000 && emptied > 1000 && reloads > 1000);
}
