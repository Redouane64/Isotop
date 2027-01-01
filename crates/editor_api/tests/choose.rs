// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Chooses a material or a model from many, without a window.

use editor_api::egui::{
    Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, load::SizedTexture,
    pos2, vec2,
};
use editor_api::{
    ChosenModel, Library, MapMaterial, MapModel, ModelDetails, Open, choose_material, choose_model,
};
use std::cell::RefCell;
use std::collections::BTreeSet;
use world::EntityTypes;

/// On the button, which is in the corner.
const BUTTON: Pos2 = pos2(60.0, 10.0);

/// Remembers which pictures were asked for.
struct Asked {
    materials: Vec<MapMaterial>,
    models: Vec<MapModel>,
    /// Of every model.
    details: ModelDetails,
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

    fn models(&self) -> Option<&[MapModel]> {
        Some(&self.models)
    }

    fn model_picture(&self, model: &str) -> Option<SizedTexture> {
        self.picture(model)
    }

    fn model_details(&self, _: &str) -> Option<&ModelDetails> {
        Some(&self.details)
    }
}

struct Window {
    context: Context,
    library: Asked,
    chosen: String,
    has_models: bool,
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
        let models = (0..256).map(|i| MapModel {
            name: format!("yard/tree-{i:03}"),
            file: format!("models/yard/tree-{i:03}.glb"),
            package: None,
        });
        Self {
            context: Context::default(),
            library: Asked {
                materials: materials.collect(),
                models: models.collect(),
                details: ModelDetails {
                    min: [-1.0, -0.25, 0.0],
                    max: [1.0, 0.25, 3.128],
                    triangles: 512,
                    problem: None,
                },
                pictures: RefCell::default(),
            },
            chosen: "stone-200".into(),
            has_models: false,
            texts: Vec::new(),
        }
    }

    fn with_models() -> Self {
        Self {
            chosen: "yard/tree-200".into(),
            has_models: true,
            ..Self::new()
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
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        };
        let (chosen, mut is_new) = (&mut self.chosen, false);
        let choose = match self.has_models {
            true => choose_model,
            false => choose_material,
        };
        self.library.pictures.take();
        let mut output = self.context.run_ui(input, |ui| {
            is_new |= choose(ui, "test", &open, chosen);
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

#[test]
fn models_are_chosen_the_same_way() {
    let mut window = Window::with_models();
    window.frame(Vec::new());
    assert_eq!(window.asked(), BTreeSet::from(["yard/tree-200".into()]));
    window.click(BUTTON);
    let asked = window.asked();
    assert!((10..=40).contains(&asked.len()), "{}", asked.len());
    window.frame(vec![Event::Text("TREE-07".into())]);
    window.frame(Vec::new());
    assert_eq!(window.asked().len(), 11, "ten are found");
    // Somewhere on the first picture.
    assert!(window.click(pos2(60.0, 80.0)));
    assert_eq!(window.chosen, "yard/tree-070");
}

#[test]
fn a_model_without_a_file_can_be_written_with_its_folder() {
    let mut window = Window::with_models();
    window.click(BUTTON);
    window.frame(vec![Event::Text("shed/later".into())]);
    let is_new = (50..720)
        .step_by(8)
        .any(|y| window.click(pos2(60.0, y as f32)));
    assert!(is_new);
    assert_eq!(window.chosen, "shed/later");
    assert_eq!(window.texts, ["shed/later (missing)"]);
}

#[test]
fn people_see_how_large_a_model_is_and_what_is_wrong_with_it() {
    let mut window = Window::with_models();
    let point = |window: &mut Window| {
        window.frame(vec![Event::PointerMoved(BUTTON)]);
        // Tooltips wait for a moment.
        for _ in 0..90 {
            window.frame(Vec::new());
        }
        window.texts.clone()
    };
    let texts = point(&mut window);
    let has = |text: &str| texts.iter().any(|other| other == text);
    assert!(has("2 x 0.5 x 3.13 m, 512 triangles"), "{texts:?}");
    assert!(has("models/yard/tree-200.glb"), "{texts:?}");
    window.library.details.problem = Some("it has no triangles".into());
    let texts = point(&mut window);
    let has = |text: &str| texts.iter().any(|other| other == text);
    assert!(has("yard/tree-200 (broken)") && has("it has no triangles"));
}

#[test]
fn no_model_is_chosen_at_first() {
    let chosen = ChosenModel::default();
    assert_eq!(chosen.get(), "");
    chosen.clone().set("yard/drum");
    assert_eq!(chosen.get(), "yard/drum");
}
