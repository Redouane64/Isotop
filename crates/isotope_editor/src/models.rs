// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saves a picture of a single model.

use crate::command_line::wrong;
use crate::maps::rounded;
use crate::screenshot::{HEIGHT, OFFSCREEN, WIDTH, encode, open};
use assets::{Asset, Model};
use commands::{Context, Error, Picture, Pictures};
use content::Maps;
use game_client::model::{BACKGROUND, camera, draws, still};
use game_client::outlines::Outlines;
use glam::{Mat4, Vec3};
use hitboxes::{Body, BodyPart};
use project::{NewFile, Workspace};
use render_api::{Frame, Overlay, Renderers};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Deserialize, JsonSchema)]
pub struct ScreenshotModel {
    /// Name of the project's folder.
    folder: String,
    /// The model, such as models/chair.glb.
    model: String,
    /// The new file, such as my-game/chair.png. Never replaces one.
    output: String,
    /// Where the camera looks, in degrees, as in maps: 90 shows the front of the
    /// model, which is -Y as in Blender. The whole model is always in the picture.
    #[serde(default = "facing")]
    #[schemars(range(min = -360.0, max = 360.0))]
    facing: f32,
    /// How far up the camera looks, in degrees. It looks down unless given.
    #[serde(default = "pitch")]
    #[schemars(range(min = -89.0, max = 89.0))]
    pitch: f32,
    /// Shows the model as this animation moves it, such as walk.
    #[serde(default)]
    animation: Option<String>,
    /// How many seconds of the animation have passed. 0 unless given.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 3600.0))]
    at: Option<f32>,
    /// Shows where shots would hit a player with this model: red is the head,
    /// orange the chest, yellow the stomach, green the arms and blue the legs.
    #[serde(default)]
    hitboxes: bool,
    /// The only renderer to use, such as soft, which needs no graphics card.
    /// The one in machine.toml unless given, or else the first that works.
    #[serde(default)]
    renderer: Option<String>,
}

/// Shows the front and a bit of the side at +X.
fn facing() -> f32 {
    125.0
}

fn pitch() -> f32 {
    -20.0
}

#[derive(Serialize, JsonSchema)]
pub struct Saved {
    /// The model in the picture.
    model: String,
    /// The new file.
    output: String,
    /// Width in pixels.
    width: u32,
    /// Height in pixels.
    height: u32,
    /// The renderer that drew it.
    renderer: String,
    /// Triangles of the model.
    triangles: usize,
    /// The names of its materials.
    materials: Vec<String>,
    /// How many bones it has.
    bones: usize,
    /// Its animations.
    animations: Vec<Length>,
    /// The points where something can be attached.
    attachments: Vec<String>,
    /// If the picture shows them.
    hitboxes: Vec<Hitbox>,
    /// The smallest corner of the box around it as shown, in metres.
    min: [f64; 3],
    /// The largest corner of the box around it as shown, in metres.
    max: [f64; 3],
    /// What its author should know, although it works.
    warning: Option<String>,
}

/// A box that shots can hit, as the file with hitboxes describes it.
#[derive(Serialize, JsonSchema)]
struct Hitbox {
    /// The bone that it follows.
    bone: Option<String>,
    /// What part of the body it is.
    part: Part,
    /// Its smallest corner, seen from the bone.
    min: [f64; 3],
    /// Its largest corner, seen from the bone.
    max: [f64; 3],
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Part {
    Head,
    Chest,
    Stomach,
    Arms,
    Legs,
}

impl From<BodyPart> for Part {
    fn from(part: BodyPart) -> Self {
        match part {
            BodyPart::Head => Self::Head,
            BodyPart::Chest => Self::Chest,
            BodyPart::Stomach => Self::Stomach,
            BodyPart::Arms => Self::Arms,
            BodyPart::Legs => Self::Legs,
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Length {
    /// What its author called it.
    name: String,
    /// How long it takes.
    seconds: f64,
}

pub fn screenshot_model(context: &mut Context, input: ScreenshotModel) -> Result<Saved, Error> {
    if !input.output.ends_with(".png") {
        let expected = "a file name that ends in .png";
        return Err(wrong("output", expected, "another name"));
    }
    if input.at.is_some() && input.animation.is_none() {
        return Err(wrong("at", "an animation as well", "none"));
    }
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let project = context.get::<Workspace>()?.open(&input.folder)?;
    let maps = Maps {
        project: Some(project),
    };
    let assets = maps.assets(registry.take().unwrap_or_default());
    let handle = assets.load::<Model>(&input.model);
    let model = handle.get();
    let warning = model.warning().map(|warning| warning.to_string());
    let file = format!("{}/{}", input.folder, input.model);
    // Without a warning, a problem means that this is only the placeholder.
    if let Some(problem) = handle.problem().filter(|_| warning.is_none()) {
        let fix = match &problem {
            assets::Error::Other(mistake) => mistake.fix.clone(),
            _ => None,
        };
        return Err(Error::Failed {
            message: problem.to_string(),
            file: Some(file),
            line: None,
            fix,
        });
    }

    let skeleton = model.skeleton.as_ref();
    let bones = skeleton.map_or(0, |skeleton| skeleton.bones.len());
    let animations = lengths(&model);
    let (bones_now, shown) = match &input.animation {
        Some(name) => {
            let (bones, shown) = bent(&model, name, input.at.unwrap_or(0.0), &file)?;
            (bones, Arc::new(shown))
        }
        None => (still(&model), model.clone()),
    };

    let renderers: Renderers = registry.take().map_err(Error::failed)?;
    let mut renderer = open(&renderers, input.renderer, OFFSCREEN)?;
    let mut draws = draws(renderer.as_mut(), &model, &bones_now).map_err(Error::failed)?;
    let mut hitboxes = Vec::new();
    if input.hitboxes {
        let body = Body::with_file(&model, &input.model, &assets);
        let pose = skeleton.map(|skeleton| {
            let mut animations = skeleton.animations.iter();
            let animation = animations.find(|a| Some(&a.name) == input.animation.as_ref());
            skeleton.pose(animation, input.at.unwrap_or(0.0))
        });
        let outlines = Outlines::new(renderer.as_mut(), &body).map_err(Error::failed)?;
        draws.extend(outlines.draws(&body.places_in(pose.as_ref())));
        hitboxes.extend(body.hitboxes().iter().map(|hitbox| Hitbox {
            bone: skeleton.map(|s| s.bones[usize::from(hitbox.bone)].name.clone()),
            part: hitbox.part.into(),
            min: rounded(hitbox.min),
            max: rounded(hitbox.max),
        }));
    }
    let frame = Frame {
        camera: camera(&shown, input.facing.to_radians(), input.pitch.to_radians()),
        area: None,
        clear: BACKGROUND,
        sky: None,
        fog: None,
        draws: &draws,
        overlay: &Overlay::default(),
    };
    let image = renderer.render(&frame).and_then(|()| renderer.capture());
    let bytes = encode(&image.map_err(Error::failed)?).map_err(Error::failed)?;
    let picture = NewFile {
        input: "output".into(),
        path: input.output.clone(),
        bytes,
    };
    context
        .get::<Workspace>()?
        .write_new(std::slice::from_ref(&picture))?;
    if let Ok(shown) = context.get_mut::<Pictures>() {
        shown.0.push(Picture {
            name: picture.path,
            png: picture.bytes,
        });
    }
    let [min, max] = shown.bounds().map(|corner| rounded(Vec3::from(corner)));
    Ok(Saved {
        model: file,
        output: input.output,
        width: WIDTH,
        height: HEIGHT,
        renderer: renderer.info().backend.into(),
        triangles: model.meshes.iter().map(|m| m.triangles.len()).sum(),
        materials: model.meshes.iter().map(|m| m.material.clone()).collect(),
        bones,
        animations,
        attachments: attachments(&model),
        hitboxes,
        min,
        max,
        warning,
    })
}

/// Where an animation moves the bones, and the shape that the model then has.
fn bent(model: &Model, name: &str, seconds: f32, file: &str) -> Result<(Vec<Mat4>, Model), Error> {
    let animations = model.skeleton.iter().flat_map(|s| &s.animations);
    let found = animations.clone().find(|animation| animation.name == name);
    let (Some(skeleton), Some(animation)) = (&model.skeleton, found) else {
        let names: Vec<_> = animations.map(|a| a.name.as_str()).collect();
        let expected = match names.is_empty() {
            true => "nothing, because the model has no animations".into(),
            false => format!("one of {}", names.join(", ")),
        };
        return Err(wrong("animation", &expected, name));
    };
    let pose = skeleton.pose(Some(animation), seconds);
    let bones = pose.matrices(skeleton);
    let mut meshes = model.meshes.clone();
    for mesh in &mut meshes {
        mesh.points = mesh.bent(&bones, pose.shapes());
        mesh.skins.clear();
        mesh.shapes.clear();
    }
    // Also refuses points that ended up too far away.
    let bent = Model::new(meshes, model.textures.clone(), None);
    let bent = bent.map_err(|mistake| Error::Failed {
        message: format!("the model {} in the animation {name}", mistake.message),
        file: Some(file.into()),
        line: None,
        fix: mistake.fix,
    })?;
    Ok((bones, bent))
}

pub fn lengths(model: &Model) -> Vec<Length> {
    let animations = model.skeleton.iter().flat_map(|s| &s.animations);
    let length = |animation: &assets::Animation| Length {
        name: animation.name.clone(),
        seconds: hundredths(animation.seconds()),
    };
    animations.map(length).collect()
}

/// The names of the points where something can be attached.
pub fn attachments(model: &Model) -> Vec<String> {
    let attachments = model.skeleton.iter().flat_map(|s| &s.attachments);
    attachments.map(|a| a.name.clone()).collect()
}

fn hundredths(seconds: f32) -> f64 {
    (f64::from(seconds) * 100.0).round() / 100.0
}
