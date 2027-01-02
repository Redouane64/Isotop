// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saves a picture of a single model.

use crate::command_line::wrong;
use crate::maps::rounded;
use crate::screenshot::{check_output, encode, open, save, usual_size};
use assets::{Asset, Model};
use commands::{Context, Error};
use content::Maps;
use game_client::model::{BACKGROUND, camera, draws, still};
use game_client::outlines::Outlines;
use glam::Vec3;
use hitboxes::{Body, BodyPart};
use project::Workspace;
use render_api::{Frame, Overlay, Renderers, Target};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, JsonSchema)]
pub struct ScreenshotModel {
    /// Name of the project's folder.
    folder: String,
    /// The model, such as models/chair.glb.
    model: String,
    /// The new file, such as my-game/chair.png. Never replaces one, and makes the folders
    /// inside the project that are missing. Unless given, no file is saved, for callers
    /// that get the picture with the answer, as agents do.
    #[serde(default)]
    output: Option<String>,
    /// Width and height in pixels. 1280 and 720 unless given.
    #[serde(default = "usual_size")]
    #[schemars(inner(range(min = 100, max = 4096)))]
    size: [u32; 2],
    /// Where the camera looks, in degrees, as in maps: 90 shows the front of the
    /// model, which is -Y as in Blender.
    #[serde(default = "facing")]
    #[schemars(range(min = -360.0, max = 360.0))]
    facing: f32,
    /// How far up the camera looks, in degrees. It looks down unless given.
    #[serde(default = "pitch")]
    #[schemars(range(min = -89.0, max = 89.0))]
    pitch: f32,
    /// How many times as large the model is in the picture: 2 shows the middle of it from
    /// half as far, and 0.5 leaves room around it. 1 unless given, which shows all of it.
    #[serde(default = "whole")]
    #[schemars(range(min = 0.1, max = 50.0))]
    zoom: f32,
    /// Shows the model as this animation moves it, such as walk.
    #[serde(default)]
    animation: Option<String>,
    /// How many seconds of the animation have passed. 0 unless given.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 3600.0))]
    at: Option<f32>,
    /// Shows where lines would hit a player with this model: red is the head,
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

fn whole() -> f32 {
    1.0
}

#[derive(Serialize, JsonSchema)]
pub struct Saved {
    /// The model in the picture.
    model: String,
    /// The new file, if one was asked for.
    output: Option<String>,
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

/// A box that lines can hit, as the file with hitboxes describes it.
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
    check_output(context, "output", input.output.as_deref())?;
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
    let shown = match &input.animation {
        Some(name) => bent(&model, name, input.at.unwrap_or(0.0), &file)?,
        None => model.at_rest(),
    };

    let renderers: Renderers = registry.take().map_err(Error::failed)?;
    let [width, height] = input.size;
    let target = Target::Offscreen { width, height };
    let mut renderer = open(&renderers, input.renderer, target)?;
    let bones_now = still(&shown);
    let mut draws = draws(renderer.as_mut(), &shown, &bones_now).map_err(Error::failed)?;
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
    let mut camera = camera(&shown, input.facing.to_radians(), input.pitch.to_radians());
    // From the same place, so that nothing is too near to be seen.
    camera.fov_y = 2.0 * ((camera.fov_y / 2.0).tan() / input.zoom).atan();
    let frame = Frame {
        camera,
        area: None,
        clear: BACKGROUND,
        sky: None,
        fog: None,
        draws: &draws,
        sprites: &[],
        overlay: &Overlay::default(),
        lights: &[],
    };
    let image = renderer.render(&frame).and_then(|()| renderer.capture());
    let bytes = encode(&image.map_err(Error::failed)?).map_err(Error::failed)?;
    save(context, vec![(String::new(), input.output.clone(), bytes)])?;
    let [min, max] = shown.bounds().map(|corner| rounded(Vec3::from(corner)));
    Ok(Saved {
        model: file,
        output: input.output,
        width,
        height,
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

/// The model as an animation moves it, without a skeleton.
fn bent(model: &Model, name: &str, seconds: f32, file: &str) -> Result<Model, Error> {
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
        mesh.look = mesh.shown_look(pose.looks());
        mesh.moving_look = None;
        mesh.skins.clear();
        mesh.shapes.clear();
    }
    // Also refuses points that ended up too far away.
    let bent = Model::new(meshes, model.textures.clone(), None);
    bent.map_err(|mistake| Error::Failed {
        message: format!("the model {} in the animation {name}", mistake.message),
        file: Some(file.into()),
        line: None,
        fix: mistake.fix,
    })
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

#[cfg(test)]
pub mod tests {
    use super::*;
    use assets::{Animation, Asset, Look, LookTrack, LookValues, MovingLook, Skeleton, Skin};

    /// The placeholder, black, which lights up within a second.
    pub fn lamp() -> Model {
        let mut lamp = Model::placeholder();
        let mut skeleton = Skeleton::still();
        skeleton.looks = vec![MovingLook {
            material: "lamp".into(),
            rest: Look {
                color: [0.0, 0.0, 0.0, 1.0],
                glow: [0.0; 3],
            },
        }];
        skeleton.animations = vec![Animation {
            name: "light".into(),
            repeats: false,
            events: Vec::new(),
            tracks: Vec::new(),
            shapes: Vec::new(),
            looks: vec![LookTrack {
                look: 0,
                step: false,
                times: vec![0.0, 1.0],
                values: LookValues::Glow(vec![[0.0; 3], [1.0; 3]]),
            }],
        }];
        let mesh = &mut lamp.meshes[0];
        mesh.skins = vec![Skin::one(0); mesh.points.len()];
        mesh.moving_look = Some(0);
        Model::new(lamp.meshes, lamp.textures, Some(skeleton)).unwrap()
    }

    #[test]
    fn a_picture_during_an_animation_shows_its_looks() {
        let shown = bent(&lamp(), "light", 0.5, "lamp").unwrap();
        assert_eq!(shown.meshes[0].look.glow, [0.5; 3]);
        assert_eq!(shown.meshes[0].look.color, [0.0, 0.0, 0.0, 1.0]);
    }
}
