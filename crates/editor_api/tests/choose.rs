// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Chooses a material from many, without a window.

use editor_api::egui::{
    Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, load::SizedTexture,
    pos2, vec2,
};
use editor_api::{Library, MapMaterial, Open, choose_material};
use std::cell::RefCell;
use std::collections::BTreeSet;
use world::EntityTypes;

/// On the button, which is in the corner.
const BUTTON: Pos2 = pos2(60.0, 10.0);

/// Remembers which pictures were asked for.
struct Asked {
    materials: Vec<MapMaterial>,
    pictures: RefCell<BTreeSet<String>>,
}

impl Library for Asked {
    fn materials(&self) -> Option<&[MapMaterial]> {
        Some(&self.materials)
    }

    fn problem(&self) -> Option<&str> {
        None
    }

    fn picture(&self, material: &str) -> Option<SizedTexture> {
        self.pictures.borrow_mut().insert(material.into());
        None
    }
}

struct Window {
    context: Context,
    library: Asked,
    chosen: String,
    /// What the last frame shows.
    texts: Vec<String>,
}

impl Window {
    fn new() -> Self {
        let materials = (0..256).map(|i| MapMaterial {
            name: format!("stone-{i:03}"),
            file: Some(format!("textures/stone-{i:03}.png")),
            package: None,
        });
        Self {
            context: Context::default(),
            library: Asked {
                materials: materials.collect(),
                pictures: RefCell::default(),
            },
            chosen: "stone-200".into(),
            texts: Vec::new(),
        }
    }

    /// Returns whether something was chosen.
    fn frame(&mut self, events: Vec<Event>) -> bool {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
            events,
            ..RawInput::default()
        };
        let types = EntityTypes::default();
        let open = Open {
            folder: "",
            map_name: "",
            map: None,
            text: "",
            revision: "",
            entity_types: &types,
            groups: &[],
            library: &self.library,
            files: &(),
            visible_marks: &(),
        };
        let (chosen, mut is_new) = (&mut self.chosen, false);
        self.library.pictures.take();
        let mut output = self.context.run_ui(input, |ui| {
            is_new |= choose_material(ui, "test", &open, chosen);
        });
        let texts = output.shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        });
        self.texts = texts.collect();
        // Nothing draws it.
        output.textures_delta.clear();
        is_new
    }

    fn click(&mut self, pos: Pos2) -> bool {
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![press(true)]);
        let is_new = self.frame(vec![press(false)]);
        self.frame(Vec::new());
        is_new
    }

    fn asked(&self) -> BTreeSet<String> {
        self.library.pictures.borrow().clone()
    }
}

#[test]
fn only_pictures_in_view_are_asked_for() {
    let mut window = Window::new();
    window.frame(Vec::new());
    assert_eq!(window.asked(), BTreeSet::from(["stone-200".into()]));
    assert_eq!(window.texts, ["stone-200"]);
    assert!(!window.click(BUTTON));
    let asked = window.asked();
    assert!(asked.contains("stone-000"), "{asked:?}");
    assert!((10..=40).contains(&asked.len()), "{}", asked.len());
}

#[test]
fn a_name_that_nothing_has_can_be_written() {
    let mut window = Window::new();
    window.click(BUTTON);
    window.frame(vec![Event::Text("later".into())]);
    window.frame(Vec::new());
    assert_eq!(window.asked().len(), 1, "something is found");
    // The offer is somewhere below the search.
    let is_new = (50..720)
        .step_by(8)
        .any(|y| window.click(pos2(60.0, y as f32)));
    assert!(is_new);
    assert_eq!(window.chosen, "later");
    assert_eq!(window.texts, ["later (missing)"]);
}
