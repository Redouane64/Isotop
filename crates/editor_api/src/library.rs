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

/// What maps of the open project can name. It is read beside the window, only while a
/// panel asks for it in every frame, and follows the files.
pub trait Library {
    /// Sorted by name. `None` until it has been read.
    fn materials(&self) -> Option<&[MapMaterial]>;

    /// Why they can't be listed.
    fn problem(&self) -> Option<&str>;

    /// A small picture of a material. `None` until it has been made. Ask only for those
    /// that can be seen, because the others are forgotten.
    fn picture(&self, material: &str) -> Option<SizedTexture>;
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
