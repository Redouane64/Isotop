// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use egui::load::SizedTexture;
use std::cell::RefCell;
use std::rc::Rc;

/// What can follow `texture` in a map: a material, or a texture without one.
#[derive(Clone, Debug, PartialEq)]
pub struct MapMaterial {
    pub name: String,
    /// `None` if it is the engine's own.
    pub file: Option<String>,
    /// The package that the file is in.
    pub package: Option<String>,
}

/// What is known about a material once its files have been read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    /// Width and height of the picture in its file, in pixels.
    pub size: [u32; 2],
    /// What it does besides showing a picture, such as "glowing".
    pub special: Vec<&'static str>,
    /// Why it can't be shown as it should be. Its picture then has magenta squares.
    pub problem: Option<String>,
}

/// What can follow `model` in a map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapModel {
    /// Such as `furniture/chair`.
    pub name: String,
    pub file: String,
    /// The package that the file is in.
    pub package: Option<String>,
}

/// What is known about a model once its file has been read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelDetails {
    /// The corners of the box around it at rest, seen from its origin, in metres.
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub triangles: usize,
    /// Why it can't be shown.
    pub problem: Option<String>,
}

/// What maps of the open project can name. It is read beside the window, only while
/// something in view asks for it in every frame, and follows the files.
pub trait Library {
    /// Sorted by name. `None` until it has been read.
    fn materials(&self) -> Option<&[MapMaterial]>;

    /// Why they can't be listed.
    fn problem(&self) -> Option<&str>;

    /// A small picture of a material. `None` until it has been made. Ask only for those
    /// that can be seen, because the others are forgotten.
    fn picture(&self, material: &str) -> Option<SizedTexture>;

    /// A larger picture, for the one that people point at. The small one until it has
    /// been made.
    fn preview(&self, material: &str) -> Option<SizedTexture> {
        self.picture(material)
    }

    /// Comes with the picture, so ask for that in the same frame.
    fn details(&self, _material: &str) -> Option<&Details> {
        None
    }

    /// Sorted by name. `None` until they have been read.
    fn models(&self) -> Option<&[MapModel]> {
        None
    }

    /// Why the models can't be listed.
    fn models_problem(&self) -> Option<&str> {
        None
    }

    /// As [`Self::picture`], but of a model at rest.
    fn model_picture(&self, _model: &str) -> Option<SizedTexture> {
        None
    }

    /// As [`Self::preview`].
    fn model_preview(&self, model: &str) -> Option<SizedTexture> {
        self.model_picture(model)
    }

    /// As [`Self::details`].
    fn model_details(&self, _model: &str) -> Option<&ModelDetails> {
        None
    }
}

/// Nothing, for tests of what doesn't need it.
impl Library for () {
    fn materials(&self) -> Option<&[MapMaterial]> {
        None
    }

    fn problem(&self) -> Option<&str> {
        None
    }

    fn picture(&self, _: &str) -> Option<SizedTexture> {
        None
    }
}

/// The texture of new shapes, and the one that gets painted. Modules share it by taking
/// `registry.slot::<ChosenTexture>().clone()`.
#[derive(Clone)]
pub struct ChosenTexture(Rc<RefCell<String>>);

impl Default for ChosenTexture {
    fn default() -> Self {
        Self(Rc::new(RefCell::new("concrete".into())))
    }
}

impl ChosenTexture {
    pub fn get(&self) -> String {
        self.0.borrow().clone()
    }

    pub fn set(&self, name: &str) {
        *self.0.borrow_mut() = name.into();
    }
}

/// The model that people place next, empty until they choose one. Modules share it as they
/// do [`ChosenTexture`].
#[derive(Clone, Default)]
pub struct ChosenModel(Rc<RefCell<String>>);

impl ChosenModel {
    pub fn get(&self) -> String {
        self.0.borrow().clone()
    }

    pub fn set(&self, name: &str) {
        *self.0.borrow_mut() = name.into();
    }
}
