// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Flashes, shaking and messages that logic on the server shows to a player.

use crate::MAX_PITCH;
use crate::scene;
use crate::session::Session;
use camera_api::Placement;
use glam::{Vec2, Vec3, vec2};
use render_api::Camera;
use std::collections::VecDeque;
use std::time::Duration;
use texts::Translation;
use ui::{Align, Rect, TextStyle, Ui};
use world::{Effect, EffectKind};

/// At least this long passes between two flashes, whatever the server says. More
/// than three in a second can cause seizures.
const FLASH_PAUSE: Duration = Duration::from_millis(350);
/// How many can shake the view at once. The oldest ends when there are more.
const MAX_SHAKES: usize = 8;
/// Lines of text at once.
const MAX_LINES: usize = 3;
/// A message goes away within this many seconds.
const FADE: f32 = 0.5;

/// What a player sees besides the world, until it is over.
#[derive(Default)]
pub struct Effects {
    flash: Option<Active<Fill>>,
    shakes: VecDeque<Active<Shake>>,
    messages: VecDeque<Active<String>>,
}

/// A color over the whole view.
#[derive(Clone, Copy, PartialEq)]
struct Fill {
    color: [u8; 3],
    /// It comes and stays, instead of going.
    stays: bool,
}

struct Shake {
    place: Vec3,
    /// In radians.
    strength: f32,
    range: f32,
}

struct Active<T> {
    what: T,
    since: Duration,
    seconds: f32,
}

impl<T> Active<T> {
    fn age(&self, now: Duration) -> f32 {
        now.saturating_sub(self.since).as_secs_f32()
    }

    /// The share that is still to come, from 1 to 0.
    fn left(&self, now: Duration) -> f32 {
        1.0 - (self.age(now) / self.seconds).min(1.0)
    }
}

impl Effects {
    /// Starts what the server has shown since the last call.
    pub fn follow(&mut self, session: &mut Session, now: Duration) {
        for effect in session.take_effects() {
            self.start(&effect, now);
        }
    }

    fn start(&mut self, effect: &Effect, now: Duration) {
        let seconds = effect.seconds();
        self.shakes.retain(|shake| shake.left(now) > 0.0);
        self.messages.retain(|message| message.left(now) > 0.0);
        match effect.kind() {
            EffectKind::Flash(color) => {
                let last = self.flash.as_ref();
                if last.is_none_or(|last| now.saturating_sub(last.since) >= FLASH_PAUSE) {
                    let what = Fill {
                        color: *color,
                        stays: false,
                    };
                    self.flash = Some(Active {
                        what,
                        since: now,
                        seconds,
                    });
                }
            }
            EffectKind::Cover(color) => {
                let what = Fill {
                    color: *color,
                    stays: true,
                };
                // It must come, but a quick change is a flash too, so it waits for its turn.
                // The same one again changes nothing.
                let since = match &self.flash {
                    Some(last) if last.what == what => return,
                    Some(last) if last.since > now => last.since,
                    Some(last) => now.max(last.since + FLASH_PAUSE),
                    None => now,
                };
                self.flash = Some(Active {
                    what,
                    since,
                    seconds,
                });
            }
            EffectKind::Shake {
                place,
                strength,
                range,
            } => {
                if self.shakes.len() == MAX_SHAKES {
                    self.shakes.pop_front();
                }
                self.shakes.push_back(Active {
                    what: Shake {
                        place: *place,
                        strength: strength.to_radians(),
                        range: *range,
                    },
                    since: now,
                    seconds,
                });
            }
            EffectKind::Message(text) => {
                // The same text again stays longer, instead of a second time.
                self.messages.retain(|message| message.what != *text);
                if self.messages.len() == MAX_LINES {
                    self.messages.pop_front();
                }
                self.messages.push_back(Active {
                    what: text.clone(),
                    since: now,
                    seconds,
                });
            }
        }
    }

    /// The camera of a player whose eyes are at `eye`. How much it shakes depends
    /// on where the player is, and not the camera.
    pub fn camera(&self, eye: Vec3, at: &Placement, now: Duration) -> Camera {
        let turn = self.turn(eye, now);
        let pitch = (at.pitch + turn.y).clamp(-MAX_PITCH, MAX_PITCH);
        scene::camera(at.position, at.yaw + turn.x, pitch)
    }

    /// How far the view is turned to the left and up, in radians.
    fn turn(&self, eye: Vec3, now: Duration) -> Vec2 {
        let turn = |shake: &Active<Shake>| {
            let Shake {
                place,
                strength,
                range,
            } = shake.what;
            let near = 1.0 - (place.distance(eye) / range).min(1.0);
            let time = shake.age(now);
            // It never repeats the same way for as long as anyone would notice.
            let swing = |a: f32, b: f32| ((time * a).cos() + (time * b).cos()) / 2.0;
            vec2(swing(41.0, 67.0), swing(47.0, 73.0)) * strength * near * shake.left(now)
        };
        let sum: Vec2 = self.shakes.iter().map(turn).sum();
        sum.clamp_length_max(Effect::MAX_STRENGTH.to_radians())
    }

    /// Goes below the crosshair and the numbers.
    pub fn draw_flash(&self, ui: &mut Ui, screen: Rect, now: Duration) {
        if let Some(flash) = &self.flash {
            let [r, g, b] = flash.what.color;
            let share = match flash.what.stays {
                true => 1.0 - flash.left(now),
                false => flash.left(now),
            };
            let alpha = (share * 255.0) as u8;
            if alpha > 0 {
                ui.fill(screen, [r, g, b, alpha]);
            }
        }
    }

    pub fn draw_messages(
        &self,
        ui: &mut Ui,
        screen: Rect,
        now: Duration,
        translation: &Translation,
    ) {
        let width = (screen.size().x - 48.0).clamp(1.0, 640.0);
        let mut top = screen.min.y + screen.size().y * 0.15;
        for message in &self.messages {
            let left = message.left(now) * message.seconds;
            let share = (left / FADE).min(1.0);
            if share == 0.0 {
                continue;
            }
            let style = TextStyle {
                size: 20.0,
                color: [255, 255, 255, (share * 255.0) as u8],
                align: Align::Center,
                face: ui::Face::NORMAL,
            };
            let text = translation.translate(&message.what);
            let text = ui::untrusted(&text, Translation::MAX_CHARS);
            let size = ui.measure(&text, &style, width);
            let middle = (screen.min.x + screen.max.x) / 2.0;
            let back = Rect::new(vec2(middle - size.x / 2.0, top), size).shrink(-6.0);
            ui.fill(back, [0, 0, 0, (share * 150.0) as u8]);
            let area = Rect::new(vec2(middle - width / 2.0, top), vec2(width, size.y));
            ui.text(area, &text, &style);
            top += size.y + 14.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn it_never_flashes_more_than_three_times_in_a_second() {
        let mut effects = Effects::default();
        let mut starts = Vec::new();
        for now in (0..5000).step_by(16) {
            effects.start(&Effect::flash([255; 3], 0.01).unwrap(), at(now));
            let since = effects.flash.as_ref().unwrap().since;
            if starts.last() != Some(&since) {
                starts.push(since);
            }
        }
        assert!(starts.len() > 10);
        for four in starts.windows(4) {
            assert!(four[3] - four[0] > at(1000), "{four:?}");
        }
    }

    #[test]
    fn a_cover_comes_and_stays_until_a_flash_takes_it_away() {
        let mut effects = Effects::default();
        let alpha = |effects: &Effects, now| {
            let mut ui = Ui::new();
            let screen = ui.begin([480, 270], 1.0);
            effects.draw_flash(&mut ui, screen, at(now));
            let target = render_api::Target::Offscreen {
                width: 480,
                height: 270,
            };
            let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
            let overlay = ui.finish(renderer.as_mut()).unwrap();
            overlay.vertices.first().map(|corner| corner.color)
        };
        effects.start(&Effect::cover([1, 2, 3], 2.0).unwrap(), at(1000));
        assert_eq!(alpha(&effects, 1000), None);
        assert_eq!(alpha(&effects, 2000), Some([1, 2, 3, 127]));
        for now in [3000, 4000, 1_000_000] {
            assert_eq!(alpha(&effects, now), Some([1, 2, 3, 255]));
        }
        // The same one again does not begin anew, but another color does.
        effects.start(&Effect::cover([1, 2, 3], 2.0).unwrap(), at(5000));
        assert_eq!(alpha(&effects, 5000), Some([1, 2, 3, 255]));
        effects.start(&Effect::cover([9, 9, 9], 1.0).unwrap(), at(6000));
        assert_eq!(alpha(&effects, 8000), Some([9, 9, 9, 255]));
        effects.start(&Effect::flash([9, 9, 9], 1.0).unwrap(), at(8000));
        assert_eq!(alpha(&effects, 8000), Some([9, 9, 9, 255]));
        assert_eq!(alpha(&effects, 8500), Some([9, 9, 9, 127]));
        assert_eq!(alpha(&effects, 9000), None);

        // One that follows a flash at once is not lost: it comes when it may.
        effects.start(&Effect::flash([255; 3], 0.1).unwrap(), at(10_000));
        effects.start(&Effect::cover([0; 3], 0.1).unwrap(), at(10_016));
        effects.start(&Effect::flash([255; 3], 0.1).unwrap(), at(10_032));
        assert_eq!(alpha(&effects, 10_200), None);
        assert_eq!(alpha(&effects, 20_000), Some([0, 0, 0, 255]));
    }

    #[test]
    fn covers_never_flash_more_than_three_times_in_a_second_either() {
        let mut effects = Effects::default();
        let mut starts = Vec::new();
        for (now, turn) in (0..5000).step_by(16).zip((0u8..=255).cycle()) {
            let effect = match turn % 3 {
                0 => Effect::cover([turn; 3], 0.01),
                1 => Effect::flash([255; 3], 0.01),
                _ => Effect::cover([0; 3], 0.01),
            };
            effects.start(&effect.unwrap(), at(now));
            let since = effects.flash.as_ref().unwrap().since;
            if starts.last() != Some(&since) {
                starts.push(since);
            }
        }
        assert!(starts.len() > 10);
        for four in starts.windows(4) {
            assert!(four[3] - four[0] > at(1000), "{four:?}");
        }
    }

    #[test]
    fn a_shake_fades_with_the_distance_and_the_time() {
        let mut effects = Effects::default();
        effects.start(&Effect::shake(Vec3::ZERO, 4.0, 2.0, 10.0).unwrap(), at(0));
        let turn = |x, now| effects.turn(Vec3::X * x, at(now)).length();
        assert!(turn(0.0, 0) > 4f32.to_radians());
        assert!((turn(5.0, 0) * 2.0 - turn(0.0, 0)).abs() < 1e-6);
        assert_eq!(turn(10.0, 0), 0.0);
        assert_eq!(turn(11.0, 0), 0.0);
        let most = |from| {
            (from..from + 200)
                .map(|now| turn(0.0, now))
                .fold(0.0, f32::max)
        };
        assert!(most(1500) < most(0) / 2.0 && most(1500) > 0.0);
        assert_eq!(turn(0.0, 2000), 0.0);
    }

    #[test]
    fn many_shakes_together_stay_bearable() {
        let mut effects = Effects::default();
        for _ in 0..100 {
            effects.start(&Effect::shake(Vec3::ZERO, 10.0, 1.0, 10.0).unwrap(), at(0));
        }
        assert_eq!(effects.shakes.len(), MAX_SHAKES);
        let up = Placement {
            position: Vec3::ONE,
            yaw: 0.0,
            pitch: MAX_PITCH,
            shows_player: true,
        };
        let camera = effects.camera(Vec3::ZERO, &up, at(0));
        assert_eq!(camera.position, up.position);
        assert!(camera.yaw.abs() < 0.18 && camera.pitch <= MAX_PITCH);
    }

    #[test]
    fn a_few_messages_are_shown_and_none_twice() {
        let mut effects = Effects::default();
        let shown = |effects: &Effects| {
            let texts = effects.messages.iter().map(|m| m.what.as_str());
            texts.collect::<Vec<_>>().join(" ")
        };
        for text in ["a", "b", "a", "c", "d"] {
            effects.start(&Effect::message(text, 1.0).unwrap(), at(0));
        }
        assert_eq!(shown(&effects), "a c d");
        effects.start(&Effect::message("e", 1.0).unwrap(), at(1000));
        assert_eq!(shown(&effects), "e");
    }
}
