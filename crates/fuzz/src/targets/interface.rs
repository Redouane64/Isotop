// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Fonts of projects, and text of other players.

use crate::{Shape, Target};
use assets::Asset;
use glam::Vec3;
use platform_api::{Composing, Event, Window};
use render_api::{Camera, Frame, Target as Place};
use std::sync::Arc;
use std::time::Duration;
use ui::{Align, Font, TextStyle, Ui, untrusted};

const MIB: usize = 1 << 20;
/// Few letters, so that most of the damage hits something that is used.
const LATIN: &[u8] = include_bytes!("../../fonts/latin.ttf");
const ARABIC: &[u8] = include_bytes!("../../fonts/arabic.ttf");
const EXPLOSION: &[u8] = include_bytes!("../../../ui/tests/explosion.ttf");

/// A window with this text in its clipboard, which an input method writes too.
struct Other<'a>(&'a str);

impl Window for Other<'_> {
    fn target(&self) -> Place {
        unreachable!("nobody asks")
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
    fn clipboard(&mut self) -> Option<String> {
        Some(self.0.into())
    }
    fn composing(&self) -> Option<Composing> {
        Some(Composing {
            text: self.0.into(),
            active: Some(self.0.len() / 3..self.0.len() / 2),
        })
    }
}

/// Pastes it into a text field, and shows it while an input method puts it together.
fn paste(text: &str) {
    let (width, height) = (480, 270);
    let mut renderer = (render_soft::BACKEND.create)(Place::Offscreen { width, height }).unwrap();
    let (mut ui, mut field) = (Ui::new(), "ab".to_string());
    for event in [
        Event::FocusLost,
        Event::FocusLost,
        Event::Shortcut('V'),
        Event::Typed('\u{8}'),
    ] {
        ui.event(&event);
        ui.exchange(&mut Other(text));
        let screen = ui.begin([width, height], 1.0);
        ui.text_field("field", screen, &mut field, 40);
        ui.finish(renderer.as_mut()).unwrap();
        assert!(field.chars().count() <= 40 && !field.contains(char::is_control));
    }
}

/// Draws text on a real renderer, which refuses what makes no sense.
fn draw(font: Option<Font>, texts: &[&str]) {
    let (width, height) = (480, 270);
    let mut renderer = (render_soft::BACKEND.create)(Place::Offscreen { width, height }).unwrap();
    let mut ui = Ui::new();
    let font = font.map(Arc::new);
    for text in texts {
        // None twice, and only what the text has.
        let missing = ui::missing_letters(text, font.as_slice());
        assert!(missing.iter().all(|letter| text.contains(*letter)));
        let twice = |(i, letter): (usize, &char)| missing[..i].contains(letter);
        assert!(!missing.iter().enumerate().any(twice));
    }
    if let Some(font) = font {
        ui.set_font(font);
    }
    let screen = ui.begin([width, height], 1.0);
    for text in texts {
        for (size, align) in [(16.0, Align::Start), (90.0, Align::Center)] {
            let style = TextStyle {
                size,
                align,
                ..Default::default()
            };
            let used = ui.text(screen, text, &style);
            assert!(used.is_finite() && used.min_element() >= 0.0);
        }
        ui.set_focus("field");
        ui.text_field("field", screen, &mut text.to_string(), 40);
    }
    let overlay = ui.finish(renderer.as_mut()).unwrap();
    let camera = Camera {
        position: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        fov_y: 1.0,
        near: 0.1,
        far: 1.0,
    };
    let frame = Frame {
        camera,
        area: None,
        clear: [0.0; 3],
        sky: None,
        fog: None,
        draws: &[],
        sprites: &[],
        overlay,
        lights: &[],
    };
    renderer.render(&frame).unwrap();
}

pub const FONT: Target = Target {
    name: "font",
    readers: &["ui::font::import", "ui::font::Font::decode"],
    shape: Shape::Packet,
    seeds: || [LATIN, ARABIC, EXPLOSION].map(Into::into).into(),
    max_len: 16 * 1024,
    max_memory: 64 * MIB,
    max_time: Duration::from_secs(5),
    run: |input| {
        let Ok(font) = ui::import(input) else {
            return false;
        };
        assert!(font.encode() == input);
        draw(Some(font), &["AVÅ fifé.\nAVA 1السَّلام,"]);
        true
    },
};

pub const PLAYER_TEXT: Target = Target {
    name: "player_text",
    readers: &[],
    shape: Shape::Text(&[
        "\u{202e}",
        "\u{202c}",
        "\u{2066}",
        "\u{2067}",
        "\u{2068}",
        "\u{2069}",
        "\u{200d}",
        "\u{200f}",
        "\u{2029}",
        "\u{301}",
        "\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}",
        "\u{0}",
        "\u{1b}[31m",
        "\u{fffd}",
        "\u{e0041}",
        "\u{fe0f}",
        "\u{1f468}\u{200d}\u{1f469}",
        "ﷺ",
        "漢字",
        "שלום",
        "हिन्दी",
        "ไทย",
        "ab",
        "12",
        "\t",
    ]),
    seeds: || {
        let text = "Hello Привет 42 (ok)\nالسَّلام عليكم 3 b, c\n\u{2067}a\u{2069} e\u{301}";
        vec![text.into(), text.replace(' ', "").into()]
    },
    // Longer than what is drawn.
    max_len: 32 * 1024,
    max_memory: 64 * MIB,
    max_time: Duration::from_secs(5),
    run: |input| {
        let Ok(text) = std::str::from_utf8(input) else {
            return false;
        };
        let safe = untrusted(text, 40);
        let inside = safe.strip_prefix('\u{2068}').unwrap();
        let inside = inside.strip_suffix('\u{2069}').unwrap();
        assert!(inside.chars().count() <= 40);
        let forbidden = |c: char| {
            c.is_control() || "\u{2028}\u{2029}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}".contains(c)
        };
        assert!(!inside.contains(forbidden));
        assert!(!inside.contains(['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}']));
        draw(None, &[text, &format!("{safe}: hi")]);
        paste(text);
        true
    },
};
