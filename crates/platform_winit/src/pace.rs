// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds out whether anybody can see the window, and when to go on if nobody can.
//!
//! Systems say so in different ways, or not at all. With Wayland, winit reports neither a
//! minimized window nor a covered one, but the screen stops saying that it has shown a
//! picture. Elsewhere, a frame that doesn't come tells the same.

use std::time::Duration;

/// Without the frame that was asked for after this long, nobody sees the window. Longer
/// than between two pictures on any screen, and short enough for the network.
const PATIENCE: Duration = Duration::from_millis(100);
/// How often to go on without a picture. About as often as a server expects to hear from a
/// player, and next to no work for the processor.
const OFTEN: Duration = Duration::from_millis(15);

#[derive(Default)]
pub struct Pace {
    /// Since when a frame is awaited.
    awaited: Option<Duration>,
    /// The system says that nobody sees the window.
    is_hidden: bool,
    /// When the app last went on without a picture, since the last frame.
    went_on: Option<Duration>,
}

impl Pace {
    /// What the system says, if it says anything.
    pub fn set_hidden(&mut self, is_hidden: bool) {
        self.is_hidden = is_hidden;
    }

    pub fn is_hidden(&self) -> bool {
        self.is_hidden
    }

    /// The app wants to draw.
    pub fn await_frame(&mut self, now: Duration) {
        self.awaited.get_or_insert(now);
    }

    /// The frame came.
    pub fn draw(&mut self) {
        self.awaited = None;
        self.went_on = None;
    }

    /// How long the app can wait until it has to go on without a picture. `None` if it
    /// awaits no frame.
    pub fn wait(&self, now: Duration) -> Option<Duration> {
        let awaited = self.awaited?;
        let due = match self.went_on {
            Some(last) => last + OFTEN,
            None if self.is_hidden => awaited,
            None => awaited + PATIENCE,
        };
        Some(due.saturating_sub(now))
    }

    /// Whether to go on without a picture now.
    pub fn goes_on_unseen(&mut self, now: Duration) -> bool {
        let is_due = self.wait(now).is_some_and(|wait| wait.is_zero());
        if is_due {
            self.went_on = Some(now);
        }
        is_due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    /// At which of these milliseconds the app goes on without a picture.
    fn unseen(pace: &mut Pace, times: std::ops::Range<u64>) -> Vec<u64> {
        times.filter(|&at| pace.goes_on_unseen(ms(at))).collect()
    }

    #[test]
    fn frames_that_come_are_all_there_is() {
        let mut pace = Pace::default();
        // As slow as a film, on a screen that saves energy.
        for frame in 0..50 {
            pace.await_frame(ms(frame * 42));
            assert_eq!(unseen(&mut pace, frame * 42..(frame + 1) * 42), [0; 0]);
            pace.draw();
        }
    }

    #[test]
    fn a_frame_that_does_not_come_stops_nothing() {
        let mut pace = Pace::default();
        pace.await_frame(ms(0));
        assert_eq!(pace.wait(ms(40)), Some(ms(60)));
        // Asking again changes nothing.
        pace.await_frame(ms(50));
        assert_eq!(unseen(&mut pace, 0..140), [100, 115, 130]);
        assert_eq!(pace.wait(ms(135)), Some(ms(10)));
        // Even much later, it happens once and not many times.
        assert_eq!(unseen(&mut pace, 9000..9010), [9000]);
        pace.draw();
        pace.await_frame(ms(9010));
        assert_eq!(pace.wait(ms(9010)), Some(ms(100)));
    }

    #[test]
    fn nobody_waits_for_a_frame_of_a_window_that_is_known_to_be_hidden() {
        let mut pace = Pace::default();
        pace.set_hidden(true);
        assert_eq!(pace.wait(ms(0)), None, "the app wants no frame");
        pace.await_frame(ms(0));
        assert_eq!(unseen(&mut pace, 0..40), [0, 15, 30]);
    }
}
