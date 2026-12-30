// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is written on top of the 3D view.

use game_shared::RETURN_SECONDS;
use glam::{Vec3, vec2};
use std::time::Duration;
use ui::{Align, Cross, Rect, TextStyle, Ui};

/// How often the numbers change. Faster, nobody could read them.
const REFRESH: Duration = Duration::from_millis(250);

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

/// The orange of Half-Life's numbers.
const ORANGE: [u8; 4] = [255, 160, 0, 255];
/// How long the screen stays red after the player got hurt.
const PAIN: Duration = Duration::from_millis(500);

/// Shows how the player is.
#[derive(Default)]
pub struct VitalsView {
    health: u8,
    /// When the player got hurt last, or died.
    hurt: Option<Duration>,
}

impl VitalsView {
    pub fn draw(&mut self, ui: &mut Ui, screen: Rect, now: Duration, (health, armor): (u8, u8)) {
        if health < self.health {
            self.hurt = Some(now);
        }
        self.health = health;
        let since = self.hurt.map(|hurt| now.saturating_sub(hurt));
        let pain = since.map_or(0.0, |since| 1.0 - since.div_duration_f32(PAIN).min(1.0));
        if health == 0 {
            ui.fill(screen, [90, 0, 0, 100]);
            if since.is_none_or(|since| since.as_secs_f32() >= RETURN_SECONDS) {
                let style = TextStyle {
                    size: 20.0,
                    align: Align::Center,
                    ..Default::default()
                };
                let area = screen.place(vec2(0.5, 0.6), vec2(320.0, 30.0));
                ui.text(area, "Press jump to return", &style);
            }
        } else if pain > 0.0 {
            ui.fill(screen, [200, 0, 0, (pain * 110.0) as u8]);
        }
        let area = screen.shrink(16.0).place(vec2(0.0, 1.0), vec2(190.0, 48.0));
        ui.fill(area.shrink(-6.0), [0, 0, 0, 110]);
        for (i, (name, points)) in [("HEALTH", health), ("ARMOR", armor)].iter().enumerate() {
            let mut area = Rect::new(area.min + vec2(i as f32 * 100.0, 0.0), area.size());
            for (size, height, text) in [
                (11.0, 14.0, name.to_string()),
                (28.0, 32.0, points.to_string()),
            ] {
                let style = TextStyle {
                    size,
                    color: ORANGE,
                    ..Default::default()
                };
                ui.text(area.cut_top(height), &text, &style);
            }
        }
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
