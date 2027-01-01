// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Sounds and music in rows, to see how loud they are and to hear them.

use editor_api::egui::{
    Align2, Button, Label, Rect, RichText, ScrollArea, Sense, TextStyle, Ui, UiBuilder, pos2, vec2,
};
use editor_api::{Asset, Open, PlayingSound, SoundDetails, UNUSED, origin};

const ROW: f32 = 40.0;
const BUTTON: f32 = 44.0;
/// From one bar of the drawing to the next.
const BAR: f32 = 3.0;

/// Only those in view are drawn and asked for.
pub fn rows(
    ui: &mut Ui,
    open: &Open,
    sounds: &[&Asset],
    playing: Option<PlayingSound>,
    height: f32,
) {
    let kind = sounds.first().map(|sound| sound.kind);
    let list = ScrollArea::vertical()
        .id_salt(("sounds", kind))
        .max_height(height.max(ROW))
        .auto_shrink([false; 2]);
    list.show_rows(ui, ROW, sounds.len(), |ui, rows| {
        for sound in &sounds[rows] {
            let is_same =
                |other: &PlayingSound| (other.kind, other.name) == (sound.kind, &sound.name);
            row(ui, open, sound, playing.filter(is_same));
        }
    });
}

fn row(ui: &mut Ui, open: &Open, sound: &Asset, playing: Option<PlayingSound>) {
    let details = open.library.sound_details(sound.kind, &sound.name);
    let problem = details.and_then(|details| details.problem.as_deref());
    ui.horizontal(|ui| {
        ui.set_height(ROW);
        let (text, hint) = match playing {
            Some(_) => ("Stop", "Ends it"),
            None => ("Play", "Plays it once, instead of another one that plays"),
        };
        let button = Button::new(text).min_size(vec2(BUTTON, ROW - 8.0));
        let button = ui
            .add_enabled(problem.is_none(), button)
            .on_hover_text(hint)
            .on_disabled_hover_text(problem.unwrap_or_default());
        if button.clicked() {
            match playing {
                Some(_) => open.library.stop_sound(),
                None => open.library.play_sound(sound.kind, &sound.name),
            }
        }
        let size = vec2(ui.available_width(), ROW);
        let (place, rest) = ui.allocate_exact_size(size, Sense::hover());
        let middle = place.top() + 19.0;
        let name = Rect::from_min_max(place.min, pos2(place.right(), middle));
        let wave =
            Rect::from_min_max(pos2(place.left(), middle), place.max).shrink2(vec2(0.0, 2.0));
        about(ui, name, sound, details);
        if let Some(details) = details.filter(|details| details.problem.is_none()) {
            let played = playing.map_or(0.0, |playing| playing.seconds / details.seconds);
            draw(ui, wave, &details.loudness, played);
        }
        rest.on_hover_ui(|ui| tooltip(ui, sound, details));
    });
}

/// The name, and the length at the right end.
fn about(ui: &mut Ui, place: Rect, sound: &Asset, details: Option<&SoundDetails>) {
    let visuals = ui.visuals();
    let (end, color) = match details {
        Some(details) if details.problem.is_some() => ("broken".into(), visuals.error_fg_color),
        Some(details) => (length(details.seconds), visuals.weak_text_color()),
        None => (String::new(), visuals.weak_text_color()),
    };
    let font = TextStyle::Small.resolve(ui.style());
    let at = place.right_center();
    let end = ui
        .painter()
        .text(at, Align2::RIGHT_CENTER, end, font, color);
    let mut name = RichText::new(&sound.name);
    if sound.is_unused() {
        name = name.weak().italics();
    }
    ui.scope_builder(
        UiBuilder::new().max_rect(place.with_max_x(end.left() - 4.0)),
        |ui| ui.add(Label::new(name).truncate().selectable(false)),
    );
}

/// Such as "1.2 s" or "3:05".
fn length(seconds: f32) -> String {
    match seconds {
        ..60.0 => format!("{seconds:.1} s"),
        _ => format!("{}:{:02}", seconds as u32 / 60, seconds as u32 % 60),
    }
}

/// How loud it is, and up to where it has played, from 0 to 1. A line if nobody knows how
/// loud it is.
fn draw(ui: &Ui, place: Rect, loudness: &[f32], played: f32) {
    let bars = (place.width() / BAR).max(1.0) as usize;
    for bar in 0..bars {
        // Each shows the loudest moment of its part.
        let start = bar * loudness.len() / bars;
        let end = ((bar + 1) * loudness.len() / bars).max(start + 1);
        let part = loudness.get(start..end.min(loudness.len()));
        let loudest = part.into_iter().flatten().copied().fold(0.0, f32::max);
        let height = (loudest.min(1.0) * place.height()).max(1.0);
        let color = match (bar as f32) < played * bars as f32 {
            true => ui.visuals().hyperlink_color,
            false => ui.visuals().weak_text_color(),
        };
        let at = pos2(place.left() + (bar as f32 + 0.5) * BAR, place.center().y);
        let bar = Rect::from_center_size(at, vec2(BAR - 1.0, height));
        ui.painter().rect_filled(bar, 0.0, color);
    }
}

fn tooltip(ui: &mut Ui, sound: &Asset, details: Option<&SoundDetails>) {
    ui.strong(&sound.name);
    match details {
        Some(SoundDetails {
            problem: Some(problem),
            ..
        }) => {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        Some(details) => {
            let (length, rate) = (length(details.seconds), details.rate);
            ui.label(format!("{length}, {rate} samples per second"));
        }
        None => {}
    }
    ui.label(origin(sound.file.as_deref(), sound.package.as_deref()));
    if sound.is_unused() {
        ui.weak(UNUSED);
    }
}
