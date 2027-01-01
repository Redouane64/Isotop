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

/// How heavy a model is, or how heavy it may be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Weight {
    pub triangles: usize,
    /// Width or height of the largest texture, in pixels.
    pub texture_size: u32,
    pub bones: usize,
}

/// How a model compares with what the settings of the project allow.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelLimits {
    /// What the model is for, such as `small_prop`.
    pub model_type: String,
    /// Whether the settings name that type, or it is only assumed.
    pub is_named: bool,
    pub limit: Weight,
    /// The file as it is.
    pub now: Weight,
    /// If the file is a lighter copy that Isotope made from a Blender file: what Blender
    /// gave.
    pub before: Option<Weight>,
    /// If the file is over its limits: what a lighter copy of it would have, or why there
    /// can't be one.
    pub lighter: Option<Result<Weight, String>>,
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

impl ModelDetails {
    /// Such as "2 x 0.5 x 3.13 m".
    pub fn size(&self) -> String {
        let size = |i: usize| {
            let size = f64::from(self.max[i]) - f64::from(self.min[i]);
            (size * 100.0).round() / 100.0
        };
        format!("{} x {} x {} m", size(0), size(1), size(2))
    }
}

/// What the panel for assets lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssetKind {
    /// What can follow `texture` in a map.
    Material,
    Model,
    Sound,
    Music,
}

/// A file that a project can use, or something of the engine.
#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub kind: AssetKind,
    /// What maps, scripts and other files call it, such as `furniture/chair`.
    pub name: String,
    /// `None` if it is the engine's own.
    pub file: Option<String>,
    /// The package that the file is in.
    pub package: Option<String>,
    /// Whether something in the project uses it. `None` until that is known.
    pub is_used: Option<bool>,
}

impl Asset {
    /// Not so for the engine's own, which nobody can remove.
    pub fn is_unused(&self) -> bool {
        self.is_used == Some(false) && self.file.is_some()
    }
}

/// A file that something names, but that is not there.
#[derive(Clone, Debug, PartialEq)]
pub struct MissingAsset {
    pub kind: AssetKind,
    pub file: String,
    /// The file that names it first, and the line there if it is known.
    pub used_by: String,
    pub line: Option<usize>,
}

/// What is known about a sound or music once its file has been read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundDetails {
    /// 0 if the file is broken, or if music does not say it.
    pub seconds: f32,
    /// Samples per second.
    pub rate: u32,
    /// How loud it is from its start to its end, each from 0 to 1. Empty for music.
    pub loudness: Vec<f32>,
    /// Why it can't be played.
    pub problem: Option<String>,
}

/// A sound that plays now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayingSound<'a> {
    pub kind: AssetKind,
    pub name: &'a str,
    /// Since its start.
    pub seconds: f32,
}

/// How to look at one model.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelView {
    pub model: String,
    /// Where the camera looks, in degrees, as in maps: 90 shows the front of the model.
    pub facing: f32,
    /// How far up the camera looks, in degrees.
    pub pitch: f32,
    /// 1 shows all of it. Larger numbers come closer.
    pub zoom: f32,
    /// Moves the model as this animation does, again and again.
    pub animation: Option<String>,
    /// Shows the boxes that lines can hit.
    pub has_hitboxes: bool,
    /// Shows the lighter copy that `ModelLimits::lighter` is about instead.
    pub is_lighter: bool,
    /// Width and height of the picture, in pixels.
    pub size: [u32; 2],
}

/// What a model can show, once its file has been read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelParts {
    /// The names of its animations with their lengths in seconds.
    pub animations: Vec<(String, f32)>,
    pub materials: Vec<String>,
    /// The points where something can be attached.
    pub attachments: Vec<String>,
}

/// What people drag from a panel to the map. Panels give it to
/// `egui::Response::dnd_set_drag_payload`.
#[derive(Clone, Debug, PartialEq)]
pub enum Dragged {
    /// Its name, as `model` in a map takes it.
    Model(String),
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

    /// How a model compares with its limits. `None` until that is known. Ask only for the
    /// one that people look at, because it takes long for a heavy one.
    fn model_limits(&self, _model: &str) -> Option<&ModelLimits> {
        None
    }

    /// A large picture of one model, from any side. Ask for it in every frame: it follows
    /// the view, the animation and the file. While a new one is drawn, this is the one
    /// before, and `None` if there is none yet of this model.
    fn model_view(&self, _view: &ModelView) -> Option<SizedTexture> {
        None
    }

    /// Comes with `model_view`, so ask for that in the same frame.
    fn model_parts(&self, _model: &str) -> Option<&ModelParts> {
        None
    }

    /// Everything that the project can use, sorted by kind and name. `None` until it has
    /// been read.
    fn assets(&self) -> Option<&[Asset]> {
        None
    }

    /// Whether nothing uses this file of the project or of a package. False until that is
    /// known.
    fn is_unused(&self, kind: AssetKind, name: &str) -> bool {
        let all = self.assets().unwrap_or_default();
        let found = all.binary_search_by(|asset| (asset.kind, &*asset.name).cmp(&(kind, name)));
        found.is_ok_and(|i| all[i].is_unused())
    }

    /// Why there is no list, or why nobody knows what is used.
    fn assets_problem(&self) -> Option<&str> {
        None
    }

    /// Files that something names, but that are not there. Empty until that is known.
    fn missing_assets(&self) -> &[MissingAsset] {
        &[]
    }

    /// `None` until the file has been read. Ask only for those that can be seen.
    fn sound_details(&self, _kind: AssetKind, _name: &str) -> Option<&SoundDetails> {
        None
    }

    /// Plays a sound or music once, instead of the one that plays now.
    fn play_sound(&self, _kind: AssetKind, _name: &str) {}

    fn stop_sound(&self) {}

    fn playing_sound(&self) -> Option<PlayingSound<'_>> {
        None
    }

    /// Why the sound that people asked for last can't be heard.
    fn sound_problem(&self) -> Option<&str> {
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
