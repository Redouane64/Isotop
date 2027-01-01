// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::vec2;
use platform_api::Key;
use tracing::Level;
use ui::{Color, Rect, TextStyle, Ui};

use crate::game::Game;
use crate::{Console, Kind, MAX_LINE, PAGE, line};

/// Of the height of the screen.
const SHARE: f32 = 0.55;
const PADDING: f32 = 8.0;
const GAP: f32 = 3.0;
const TEXT: f32 = 13.0;
const ROW: f32 = 20.0;
const FIELD: &str = "console";
const BACK: Color = [16, 18, 22, 235];
const LINE: Color = [217, 153, 51, 255];
const PALE: Color = [160, 163, 170, 255];

fn color(kind: Kind) -> Color {
    match kind {
        Kind::Typed => [255, 255, 255, 255],
        Kind::Answer => [200, 220, 255, 255],
        Kind::Problem | Kind::Message(Level::ERROR) => [255, 130, 110, 255],
        Kind::Message(Level::WARN) => [250, 205, 90, 255],
        Kind::Message(Level::INFO) => [205, 207, 212, 255],
        Kind::Message(_) => PALE,
    }
}

fn style(color: Color) -> TextStyle {
    TextStyle {
        size: TEXT,
        color,
        ..Default::default()
    }
}

/// See [`Console::draw`].
pub fn draw(console: &mut Console, ui: &mut Ui, screen: Rect, game: &Game) -> Option<String> {
    let height = (screen.size().y * SHARE).round();
    let area = Rect::new(screen.min, vec2(screen.size().x, height));
    ui.fill(area, BACK);
    ui.fill(
        Rect::new(vec2(area.min.x, area.max.y), vec2(area.size().x, 1.0)),
        LINE,
    );
    let mut free = area.shrink(PADDING);
    let bottom = free.max.y;
    let field = Rect::new(vec2(free.min.x, bottom - ROW), vec2(free.size().x, ROW));
    let hints = Rect::new(field.min - vec2(0.0, ROW), field.size());
    free.max.y = hints.min.y - GAP;

    ui.set_focus(FIELD);
    console.pass_events(ui);
    let line = &mut console.line;
    let is_entered = ui.interact_text(FIELD, field, line, MAX_LINE).is_chosen;
    let special = console.special.take();
    match special {
        Some(Key::Up) => console.step_back(-1),
        Some(Key::Down) => console.step_back(1),
        Some(Key::PageUp) => console.below += PAGE,
        Some(Key::PageDown) => console.below = console.below.saturating_sub(PAGE),
        Some(Key::Tab) => {
            let completion = line::complete(&console.commands, game, &console.line);
            completion.apply(&mut console.line);
        }
        _ => {}
    }
    if matches!(special, Some(Key::Up | Key::Down | Key::Tab)) {
        ui.move_caret_to_end();
    }
    console.pass_events(ui);
    console.is_behind = !console.events.is_empty();
    ui.fill(field, [34, 37, 44, 255]);
    let typed = style([255; 4]);
    let inside = field.shrink(2.0);
    ui.edited_text(FIELD, inside, &console.line, &typed);
    ui.clip(hints, |ui| {
        let hint = hint(console, game);
        ui.text(
            Rect::new(hints.min + vec2(2.0, 3.0), vec2(f32::INFINITY, ROW)),
            &hint,
            &style(PALE),
        );
    });
    ui.clip(free, |ui| draw_entries(console, ui, free));
    is_entered.then(|| std::mem::take(&mut console.line))
}

/// What can be typed next.
fn hint(console: &Console, game: &Game) -> String {
    let typed = console.line.trim_start();
    if typed.is_empty() {
        return match console.below {
            0 => "help lists the commands. Tab completes, Up brings back what you typed.".into(),
            _ => "Page Down goes back to the newest messages.".into(),
        };
    }
    let choices = line::complete(&console.commands, game, &console.line).choices;
    let choices = choices.join("   ");
    let name = typed.split_whitespace().next().unwrap_or_default();
    match console.commands.commands.get(name) {
        Some(_) if typed.contains(char::is_whitespace) && !choices.is_empty() => choices,
        Some(info) => format!("{}: {}", commands::line::usage(info), info.description),
        None if choices.is_empty() => commands::line::unknown(name),
        None => choices,
    }
}

/// From the bottom to the top, as many as there is space for.
fn draw_entries(console: &mut Console, ui: &mut Ui, area: Rect) {
    let count = console.entries.iter().filter(|entry| console.shows(entry));
    console.below = console.below.min(count.count().saturating_sub(1));
    let shown = console.entries.iter().rev();
    let shown = shown.filter(|entry| console.shows(entry));
    let mut bottom = area.max.y;
    for entry in shown.skip(console.below) {
        if bottom <= area.min.y {
            break;
        }
        let style = style(color(entry.kind));
        let width = area.size().x;
        let height = ui.measure(&entry.text, &style, width).y;
        bottom -= height;
        let place = Rect::new(vec2(area.min.x, bottom), vec2(width, height));
        ui.text(place, &entry.text, &style);
        bottom -= 1.0;
    }
}
