// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts show, in the language of the player.

use game_client::scene::camera;
use game_client::views;
use glam::{Vec2, Vec3};
use render_api::{Frame, Target};
use texts::{Translation, TranslationFile};
use ui::{Rect, Ui};
use view_scripts::{Form, Shape};
use world::{ScreenPlace, ScreenText};

fn draw(content: impl FnOnce(&mut Ui, Rect)) -> Vec<u8> {
    let target = Target::Offscreen {
        width: 480,
        height: 270,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let mut ui = Ui::new();
    let screen = ui.begin([480, 270], 1.0);
    content(&mut ui, screen);
    let frame = Frame {
        camera: camera(Vec3::ZERO, 0.0, 0.0),
        area: None,
        clear: [0.0; 3],
        sky: None,
        fog: None,
        draws: &[],
        sprites: &[],
        overlay: ui.finish(renderer.as_mut()).unwrap(),
        lights: &[],
    };
    renderer.render(&frame).unwrap();
    renderer.capture().unwrap().rgba
}

/// The server says the same to everybody.
#[test]
fn a_text_of_a_script_is_translated_if_all_of_it_matches() {
    let file = "name = 'Deutsch'\n[texts]\n'Find the key' = 'Finde den Schlüssel'";
    let german = TranslationFile::read(file.as_bytes()).unwrap().translation;
    let none = Translation::default();
    let both = |text: &str, translation: &Translation| {
        let text = ScreenText::new(text).unwrap();
        let shape = Shape {
            place: None,
            offset: Vec2::ZERO,
            color: [255; 4],
            form: Form::Text {
                text: text.clone(),
                size: 20.0,
                font: None,
            },
        };
        let texts = [(ScreenPlace::Top, text)];
        [
            draw(|ui, screen| views::texts(ui, screen, &texts, translation)),
            draw(|ui, screen| views::shapes(ui, screen, [&shape].into_iter(), translation)),
        ]
    };
    let written = both("Finde den Schlüssel", &none);
    assert!(both("Find the key", &german) == written);
    assert!(both("Find the key", &none) != written);
    let other = "Find the key!";
    assert!(both(other, &german) == both(other, &none));
}
