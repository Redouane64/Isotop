// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Asks the person at the window whether a command of an agent may run.

use mcp::Question;
use std::time::Duration;
use ui_egui::egui::{
    Align2, Area, Button, Frame, Id, Order, PointerButton, RichText, ScrollArea, Stroke, Ui,
    style::ScrollStyle, vec2,
};

/// The buttons do nothing for so long, because the person may be about to click
/// something else in this place.
const MOMENT: Duration = Duration::from_millis(1500);
const WIDTH: f32 = 520.0;
/// Of what the agent wrote. The rest can be scrolled to.
const HEIGHT: f32 = 160.0;
/// Above the bottom of the window, where nothing else has a button.
const ABOVE: f32 = 60.0;
/// Between the buttons.
const APART: f32 = 40.0;

/// The question that the window shows.
pub struct Asked {
    question: Question,
    /// When the person could first see it.
    since: Option<Duration>,
}

impl Asked {
    pub fn new(question: Question) -> Self {
        Self {
            question,
            since: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.question.is_open()
    }

    /// The buttons need their moment once more.
    pub fn wait_again(&mut self) {
        self.since = None;
    }

    /// In front of everything else, which keeps its place.
    pub fn show(&mut self, ui: &mut Ui, now: Duration) {
        if !self.is_open() {
            return;
        }
        let since = *self.since.get_or_insert(now);
        let rest = (since + MOMENT).saturating_sub(now);
        // For the buttons, and for the seconds that are left.
        let next = if rest.is_zero() { MOMENT } else { rest };
        ui.ctx()
            .request_repaint_after(next.min(Duration::from_secs(1)));
        Area::new(Id::unique("question"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -ABOVE))
            .show(ui.ctx(), |ui| {
                let color = ui.visuals().warn_fg_color;
                let frame = Frame::popup(ui.style()).stroke(Stroke::new(2.0, color));
                frame.show(ui, |ui| self.ask(ui, rest.is_zero()));
            });
    }

    fn ask(&self, ui: &mut Ui, is_ready: bool) {
        let question = &self.question;
        ui.set_width(WIDTH);
        ui.strong(format!("An agent wants to run {}", question.command));
        ui.label(&question.description);
        ui.label("This can't be undone.");
        if !question.input.is_empty() {
            ui.weak("The agent wrote this input:");
            Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                // The usual bar appears only under the pointer.
                ui.spacing_mut().scroll = ScrollStyle::solid();
                let list = ScrollArea::vertical().max_height(HEIGHT);
                list.show(ui, |ui| {
                    for line in &question.input {
                        ui.label(RichText::new(line).monospace());
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            // Only a click counts, no key that was meant for something else.
            let button = |ui: &mut Ui, text: &str, hint: &str| {
                let button = ui
                    .add_enabled(is_ready, Button::new(text))
                    .on_hover_text(hint);
                let why = "In a moment, so that no click meant for something else counts";
                let button = button.on_disabled_hover_text(why);
                is_ready && button.clicked_by(PointerButton::Primary)
            };
            if button(
                ui,
                "Refuse",
                "The command doesn't run, and the agent is told so",
            ) {
                question.answer(false);
            }
            ui.add_space(APART);
            if button(ui, "Allow", "Runs the command, this one time") {
                question.answer(true);
            }
            ui.add_space(APART);
            let seconds = question.left().as_secs();
            ui.weak(format!("Refused by itself in {seconds} seconds"));
        });
    }
}
