// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is written on top of the 3D view.

use crate::session::Session;
use glam::{Vec3, vec2};
use std::collections::BTreeMap;
use std::time::Duration;
use ui::{Align, Color, Cross, Rect, TextStyle, Ui};
use weapons::{Gun, Weapon};
use world::{ScreenPlace, ScreenText};

/// How often the numbers change. Faster, nobody could read them.
const REFRESH: Duration = Duration::from_millis(250);
/// From texts to the edges of the screen, in units.
const MARGIN: f32 = 20.0;
/// From texts to the edges of the box behind them.
const PADDING: f32 = 6.0;
const BACK: Color = [0, 0, 0, 130];

/// Shows how much of a map is prepared, from 0 to 1.
pub fn loading(ui: &mut Ui, screen: Rect, share: f32) {
    let mut area = screen.place(vec2(0.5, 0.5), vec2(320.0, 40.0));
    let style = TextStyle {
        align: Align::Center,
        ..Default::default()
    };
    let text = format!("Loading {}%", (share * 100.0) as u32);
    ui.text(area.cut_top(28.0), &text, &style);
    ui.fill(area, [48, 48, 48, 255]);
    area.max.x = area.min.x + area.size().x * share;
    ui.fill(area, [217, 153, 51, 255]);
}

/// Shows the middle of the screen, which is what the player looks at.
pub fn crosshair(ui: &mut Ui, screen: Rect) {
    let cross = Cross {
        gap: 4.0,
        length: 6.0,
        thickness: 1.0,
        color: [255; 4],
        // Keeps it visible in front of something bright.
        edge: [0, 0, 0, 160],
    };
    ui.cross(screen, &cross);
}

/// Shows below the crosshair that the use key reaches something.
pub fn use_hint(ui: &mut Ui, screen: Rect, is_held: bool) {
    let middle = (screen.min + screen.max) / 2.0;
    let area = Rect::new(middle + vec2(-13.0, 22.0), vec2(26.0, 26.0));
    let (back, letter) = match is_held {
        true => ([217, 153, 51, 255], [0, 0, 0, 255]),
        false => ([0, 0, 0, 150], [255; 4]),
    };
    ui.fill(area, back);
    ui.frame(area, 1.0, [255, 255, 255, 200]);
    let style = TextStyle {
        size: 16.0,
        color: letter,
        align: Align::Center,
    };
    let height = ui.measure("E", &style, 26.0).y;
    let line = area.place(vec2(0.5, 0.5), vec2(26.0, height));
    ui.text(line, "E", &style);
}

/// The weapon that this player holds, if it needs ammunition.
pub fn loaded_gun(session: &Session, weapons: &BTreeMap<String, Weapon>) -> Option<Gun> {
    let weapon = weapons.get(session.weapon()?)?;
    let own = session.gun()?;
    weapon.ammunition.as_ref().map(|_| own.gun)
}

/// Shows what is in the magazine and the spare, darker during a reload. Returns the
/// height that [`texts`] must leave free for it.
pub fn ammunition(ui: &mut Ui, screen: Rect, gun: &Gun) -> f32 {
    let brightness = if gun.reloaded.is_some() { 110 } else { 255 };
    let style = TextStyle {
        size: 20.0,
        color: [brightness, brightness, brightness, 255],
        ..Default::default()
    };
    let text = format!("{} / {}", gun.magazine, gun.spare);
    let free = screen.shrink(MARGIN);
    let size = ui.measure(&text, &style, free.size().x);
    let area = free.place(vec2(1.0, 1.0), size);
    ui.fill(area.shrink(-PADDING), BACK);
    ui.text(area, &text, &style);
    size.y + 2.0 * PADDING + 8.0
}

/// Shows what stays on the screen, such as a score. The one at the bottom right
/// leaves this height free below it.
pub fn texts(
    ui: &mut Ui,
    screen: Rect,
    texts: &[(ScreenPlace, ScreenText)],
    free_at_bottom_right: f32,
) {
    let free = screen.shrink(MARGIN);
    for (place, text) in texts {
        let (x, y) = match place {
            ScreenPlace::TopLeft => (0.0, 0.0),
            ScreenPlace::Top => (0.5, 0.0),
            ScreenPlace::TopRight => (1.0, 0.0),
            ScreenPlace::BottomLeft => (0.0, 1.0),
            ScreenPlace::Bottom => (0.5, 1.0),
            ScreenPlace::BottomRight => (1.0, 1.0),
        };
        let style = TextStyle {
            size: 20.0,
            align: Align::Center,
            ..Default::default()
        };
        let lines = text.as_str().split('\n');
        let lines: Vec<_> = lines
            .map(|line| ui::untrusted(line, ScreenText::MAX_BYTES))
            .collect();
        let text = lines.join("\n");
        // Leaves room for the texts beside it.
        let widest = (free.size().x / 3.0 - 16.0).max(1.0);
        let size = ui.measure(&text, &style, widest);
        let mut free = free;
        if *place == ScreenPlace::BottomRight {
            free.max.y -= free_at_bottom_right;
        }
        let area = free.place(vec2(x, y), size);
        ui.fill(area.shrink(-PADDING), BACK);
        ui.text(area, &text, &style);
    }
}

/// Frame times and the player's position. Off until someone asks for it.
#[derive(Default)]
pub struct DebugView {
    pub is_on: bool,
    last_frame: Option<Duration>,
    /// Since the numbers changed last.
    frames: u32,
    time: Duration,
    slowest: Duration,
    text: String,
}

impl DebugView {
    /// Call it for every frame, also while the view is off.
    pub fn count_frame(&mut self, now: Duration) {
        let Some(last) = self.last_frame.replace(now) else {
            return;
        };
        let time = now.saturating_sub(last);
        self.frames += 1;
        self.time += time;
        self.slowest = self.slowest.max(time);
        if self.time >= REFRESH {
            let average = self.time.as_secs_f64() / f64::from(self.frames);
            let slowest = self.slowest.as_secs_f64() * 1000.0;
            self.text = format!(
                "{:.1} ms a frame ({:.0} fps), slowest {slowest:.1} ms",
                average * 1000.0,
                1.0 / average
            );
            (self.frames, self.time, self.slowest) = Default::default();
        }
    }

    pub fn draw(&self, ui: &mut Ui, screen: Rect, position: Option<Vec3>) {
        if !self.is_on {
            return;
        }
        let mut text = self.text.clone();
        if let Some(Vec3 { x, y, z }) = position {
            text += &format!("\nx {x:.2}  y {y:.2}  z {z:.2}");
        }
        let style = TextStyle {
            size: 13.0,
            ..Default::default()
        };
        let area = screen.shrink(8.0);
        let size = ui.measure(&text, &style, area.size().x);
        let area = Rect::new(area.min, size);
        ui.fill(area.shrink(-4.0), [0, 0, 0, 160]);
        ui.text(area, &text, &style);
    }
}
