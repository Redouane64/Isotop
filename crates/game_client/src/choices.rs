// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::f32::consts::PI;
use std::time::Duration;

use audio_api::Group;
use platform_api::Window;
use settings::{Look, Settings, Value, name};

use crate::sounds::Sounds;

/// Radians for each step of the mouse with sensitivity 1, as in Half-Life.
const MOUSE_SPEED: f32 = 0.022 * PI / 180.0;

/// The settings of the player, as this client uses them.
pub struct Choices {
    pub settings: Settings,
    look: Look,
    /// Radians for each step of the mouse, to the sides and up. The second is below 0
    /// for someone who wants it the other way around.
    pub mouse_speed: [f32; 2],
    /// Shows when something can be used.
    pub use_hint: bool,
    pub text_size: f32,
    /// In radians.
    pub field_of_view: f32,
    full_screen: FullScreen,
}

/// The window may need a moment to do what it is told, and it can also change by
/// itself. So only a change of what it says tells something new.
#[derive(Default)]
struct FullScreen {
    asked: bool,
    seen: bool,
}

impl Choices {
    pub fn new(settings: Settings, sounds: &mut Sounds) -> Self {
        let mut choices = Self {
            settings,
            look: Look::default(),
            mouse_speed: [0.0; 2],
            use_hint: false,
            text_size: 1.0,
            field_of_view: 1.0,
            full_screen: FullScreen::default(),
        };
        choices.take(sounds);
        choices
    }

    /// In every frame.
    pub fn apply(&mut self, window: &mut dyn Window, sounds: &mut Sounds, now: Duration) {
        self.settings.update(now);
        let FullScreen { asked, seen } = &mut self.full_screen;
        let is_full = window.is_full_screen();
        if std::mem::replace(seen, is_full) != is_full && *asked != is_full {
            *asked = is_full;
            // A switch takes every switch.
            let _ = self.settings.set(name::FULL_SCREEN, Value::Switch(is_full));
        }
        let wanted = self.settings.is_on(name::FULL_SCREEN);
        if std::mem::replace(asked, wanted) != wanted {
            window.set_full_screen(wanted);
        }
        self.take(sounds);
    }

    fn take(&mut self, sounds: &mut Sounds) {
        let settings = &self.settings;
        if settings.changed(&mut self.look).is_empty() {
            return;
        }
        let number = |name| settings.number(name) as f32;
        let speed = number(name::MOUSE_SENSITIVITY) * MOUSE_SPEED;
        let up = if settings.is_on(name::INVERT_MOUSE) {
            -speed
        } else {
            speed
        };
        self.mouse_speed = [speed, up];
        self.use_hint = settings.is_on(name::USE_HINT);
        self.text_size = number(name::TEXT_SIZE);
        self.field_of_view = number(name::FIELD_OF_VIEW).to_radians();
        for (group, volume) in [
            (Group::Effects, name::VOLUME_EFFECTS),
            (Group::Music, name::VOLUME_MUSIC),
            (Group::Interface, name::VOLUME_INTERFACE),
        ] {
            sounds.set_volume(group, number(volume) * number(name::VOLUME));
        }
    }
}
