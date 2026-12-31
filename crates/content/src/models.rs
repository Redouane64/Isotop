// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds the shapes of the models that a map places. The map only names them.

use assets::{Assets, Error, Mistake, Model, Transparency};
use glam::Vec3;
use map_api::{MAX_MODEL_FILES, Map, ModelShape, PlacedModel, Reach};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Of all different models of a map together, as far as light is concerned. They take
/// 36 MB.
const MAX_TRIANGLES: usize = 1_000_000;

/// What a file gives to every model that shows it.
struct Shape {
    shape: Arc<ModelShape>,
    reach: Reach,
}

/// Fills in what the models of a map look like and what players bump into. One that
/// can't be used stays as it is: it shows nothing and blocks nothing. Returns why, once
/// for each file and for each place that is wrong, and writes it to the log. `name` is
/// that of the map.
pub fn place_models(map: &mut Map, assets: &Assets, name: &str) -> Vec<project::Error> {
    let mut left = MAX_TRIANGLES;
    let mut shapes: BTreeMap<String, Option<Shape>> = BTreeMap::new();
    let mut problems = Vec::new();
    let mut has_too_many = false;
    // Those of an entity are not here yet, because nothing moves them.
    for model in map.models.iter_mut().filter(|model| model.mover.is_none()) {
        let mut tell = |line, mistake: Mistake| {
            problems.push(project::Error {
                file: name.into(),
                line,
                message: mistake.message,
                fix: mistake.fix,
            });
        };
        if !shapes.contains_key(&model.name) {
            if shapes.len() == MAX_MODEL_FILES {
                if !std::mem::replace(&mut has_too_many, true) {
                    tell(model.line, too_many_files());
                }
                continue;
            }
            let shape = load(&model.file(), assets, &mut left);
            let (shape, mistake) = match shape {
                Ok((shape, mistake)) => (Some(shape), mistake),
                Err(mistake) => (None, Some(mistake)),
            };
            if let Some(mistake) = mistake {
                tell(model.line, mistake);
            }
            shapes.insert(model.name.clone(), shape);
        }
        if let Some(Some(shape)) = shapes.get(&model.name)
            && let Err(mistake) = place(model, shape)
        {
            tell(model.line, mistake);
        }
    }
    for problem in &problems {
        let project::Error {
            line, message, fix, ..
        } = problem;
        tracing::warn!(map = name, line, error = message, fix, "a model of a map");
    }
    problems
}

fn place(model: &mut PlacedModel, shape: &Shape) -> Result<(), Mistake> {
    model.shape = Some(shape.shape.clone());
    model.brushes = shape.reach.place(model).into_iter().collect();
    if model.brushes.is_empty() && model.solid != map_api::Solid::None {
        return Err(Mistake::with_fix(
            format!(
                "nobody can bump into the model {}, because it reaches out of the largest map",
                model.file()
            ),
            "move it towards the middle of the map, make it smaller, or write solid none",
        ));
    }
    Ok(())
}

/// What a file gives, perhaps with something that its author should know. `left` is how
/// many triangles there is still room for.
fn load(
    file: &str,
    assets: &Assets,
    left: &mut usize,
) -> Result<(Shape, Option<Mistake>), Mistake> {
    let loaded = assets.load::<Model>(file);
    let model = loaded.get();
    // Without a warning, a problem means that this is only the placeholder.
    if let (Some(problem), None) = (loaded.problem(), assets::Asset::warning(&*model)) {
        return Err(unusable(file, problem));
    }
    let model = match model.skeleton {
        // The others would only copy its pictures.
        Some(_) => Arc::new(model.at_rest()),
        None => model,
    };
    let points = model.meshes.iter().flat_map(|mesh| &mesh.points);
    let reach = Reach::of(points.map(|point| point.position.into()));
    let reach = reach.ok_or_else(|| Mistake::from(format!("the model {file} has no points")))?;
    let [min, max] = model.bounds().map(Vec3::from);
    let solid = |mesh: &&assets::Mesh| mesh.transparency == Transparency::None;
    let meshes = || model.meshes.iter().filter(solid);
    let count: usize = meshes().map(|mesh| mesh.triangles.len()).sum();
    let (opaque, mistake) = match left.checked_sub(count) {
        Some(rest) => {
            *left = rest;
            let triangles = meshes().flat_map(|mesh| {
                let corner = |i: u32| Vec3::from(mesh.points[i as usize].position);
                mesh.triangles.iter().map(move |t| t.map(corner))
            });
            (triangles.collect(), None)
        }
        None => (Vec::new(), Some(too_many_triangles(file))),
    };
    let shape = Arc::new(ModelShape { min, max, opaque });
    Ok((Shape { shape, reach }, mistake))
}

fn unusable(file: &str, problem: Error) -> Mistake {
    let fix = match &problem {
        Error::Missing => Some("add the file, or use the name of another model".into()),
        Error::Other(mistake) => mistake.fix.clone(),
        Error::Unreadable(_) => None,
    };
    Mistake {
        line: None,
        message: format!("the model {file} {problem}"),
        fix,
    }
}

fn too_many_files() -> Mistake {
    Mistake::with_fix(
        format!(
            "this map uses more than {MAX_MODEL_FILES} different models, and those from this \
             line on are left out"
        ),
        "use the same model in more places",
    )
}

fn too_many_triangles(file: &str) -> Mistake {
    Mistake::with_fix(
        format!(
            "the model {file} throws no shadow, because the models of this map have more than \
             {MAX_TRIANGLES} triangles together"
        ),
        "use fewer different models, or make lighter ones with the command reduce-model",
    )
}

/// Everything that players bump into at the models of a map, as a text. Two programs
/// can only play together if they agree on it.
pub(crate) fn solid_text(map: &Map) -> String {
    let mut text = String::new();
    for (index, model) in map.models.iter().enumerate() {
        for face in model.brushes.iter().flat_map(|brush| brush.faces()) {
            let [x, y, z] = face.plane.normal.to_array().map(f32::to_bits);
            let distance = face.plane.distance.to_bits();
            text += &format!("{index} {x:x} {y:x} {z:x} {distance:x}\n");
        }
    }
    text
}
