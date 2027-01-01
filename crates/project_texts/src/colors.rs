// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use editor_api::egui::text::{LayoutJob, TextFormat};
use editor_api::egui::{Color32, FontId, TextStyle, Ui};
use highlight_api::{Highlighters, Part, Span};

/// Finds the colors of the text in the panel, once for each change.
pub struct Colors {
    highlighters: Highlighters,
    file: String,
    text: String,
    spans: Vec<Span>,
}

impl Colors {
    pub fn new(highlighters: Highlighters) -> Self {
        Self {
            highlighters,
            file: String::new(),
            text: String::new(),
            spans: Vec::new(),
        }
    }

    /// Never breaks a line, so that the numbers stay beside their lines.
    pub fn layout(&mut self, ui: &Ui, file: &str, text: &str) -> LayoutJob {
        if self.file != file || self.text != text {
            self.spans = self.highlighters.spans(file, text);
            (self.file, self.text) = (file.into(), text.into());
        }
        let font = TextStyle::Monospace.resolve(ui.style());
        let usual = ui.visuals().widgets.inactive.text_color();
        job(text, &self.spans, &font, usual)
    }
}

fn job(text: &str, spans: &[Span], font: &FontId, usual: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut add = |text: &str, color| {
        if !text.is_empty() {
            job.append(text, 0.0, TextFormat::simple(font.clone(), color));
        }
    };
    let mut end = 0;
    for (range, part) in spans {
        add(&text[end..range.start], usual);
        add(&text[range.clone()], color(*part));
        end = range.end;
    }
    add(&text[end..], usual);
    if text.is_empty() {
        // The cursor takes its height from this.
        job.append("", 0.0, TextFormat::simple(font.clone(), usual));
    }
    job
}

/// Readable on the dark background of the editor.
fn color(part: Part) -> Color32 {
    match part {
        Part::Comment => Color32::from_rgb(128, 150, 128),
        Part::Text => Color32::from_rgb(224, 168, 120),
        Part::Number => Color32::from_rgb(184, 214, 146),
        Part::Keyword => Color32::from_rgb(200, 150, 220),
        Part::Name => Color32::from_rgb(124, 186, 240),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_api::egui::{Context, RawInput};
    use highlight_api::Highlighter;
    use std::cell::Cell;
    use std::rc::Rc;

    /// Every `1` is a number.
    struct Ones(Rc<Cell<usize>>);

    impl Highlighter for Ones {
        fn file_ending(&self) -> &'static str {
            "ones"
        }

        fn spans(&self, text: &str) -> Vec<Span> {
            self.0.set(self.0.get() + 1);
            let ones = text.match_indices('1');
            ones.map(|(at, _)| (at..at + 1, Part::Number)).collect()
        }
    }

    #[test]
    fn nothing_is_lost_and_each_change_is_read_once() {
        let runs = Rc::new(Cell::new(0));
        let highlighters = Highlighters::default();
        let mut colors = Colors::new(highlighters.clone());
        // Modules can come after the panel.
        highlighters.register(Ones(runs.clone())).unwrap();
        let texts = [
            ("a.ones", "", 1),
            ("a.ones", "ä1ö\r\n11\n", 2),
            ("a.ones", "ä1ö\r\n11\n", 2),
            ("b.other", "ä1ö\r\n11\n", 2),
            ("a.ones", "1", 3),
        ];
        let mut output = Context::default().run_ui(RawInput::default(), |ui| {
            runs.set(0);
            for (file, text, count) in texts {
                let job = colors.layout(ui, file, text);
                assert_eq!((job.text.as_str(), runs.get()), (text, count));
                assert!(job.wrap.max_width.is_infinite());
                let numbers = job.sections.iter();
                let numbers = numbers.filter(|one| one.format.color == color(Part::Number));
                let numbers =
                    numbers.map(|one| &text[one.byte_range.start.0..one.byte_range.end.0]);
                let numbers: String = numbers.collect();
                let ones = match file {
                    "a.ones" => "1".repeat(text.matches('1').count()),
                    _ => String::new(),
                };
                assert_eq!(numbers, ones, "{text:?}");
            }
        });
        output.textures_delta.clear();
    }
}
