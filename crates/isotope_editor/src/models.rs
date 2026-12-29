// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saves a picture of a single model.

use crate::command_line::wrong;
use crate::maps::rounded;
use crate::screenshot::{HEIGHT, WIDTH, encode, open};
use assets::{Asset, Model};
use commands::{Context, Error, Pictures};
use content::Maps;
use game_client::model::{BACKGROUND, camera, draws};
use glam::Vec3;
use project::{NewFile, Workspace};
use render_api::{Frame, Overlay, Renderers};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
    /// The smallest corner of the box around it, in metres.
    min: [f64; 3],
    /// The largest corner of the box around it, in metres.
    max: [f64; 3],
    /// What its author should know, although it works.
    warning: Option<String>,
}

pub fn screenshot_model(context: &mut Context, input: ScreenshotModel) -> Result<Saved, Error> {
    if !input.output.ends_with(".png") {
        let expected = "a file name that ends in .png";
        return Err(wrong("output", expected, "another name"));
    }
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let project = context.get::<Workspace>()?.open(&input.folder)?;
    let maps = Maps {
        project: Some(project),
    };
    let assets = maps.assets(registry.take().unwrap_or_default());
    let handle = assets.map_err(Error::failed)?.load::<Model>(&input.model);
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

    let renderers: Renderers = registry.take().map_err(Error::failed)?;
    let mut renderer = open(&renderers, input.renderer)?;
    let draws = draws(renderer.as_mut(), &model).map_err(Error::failed)?;
    let frame = Frame {
        camera: camera(&model, input.facing.to_radians(), input.pitch.to_radians()),
        clear: BACKGROUND,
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
        shown.0.push(picture.bytes);
    }
    let [min, max] = model.bounds().map(|corner| rounded(Vec3::from(corner)));
    Ok(Saved {
        model: file,
        output: input.output,
        width: WIDTH,
        height: HEIGHT,
        renderer: renderer.info().backend.into(),
        triangles: model.meshes.iter().map(|m| m.triangles.len()).sum(),
        materials: model.meshes.iter().map(|m| m.material.clone()).collect(),
        min,
        max,
        warning,
    })
}
