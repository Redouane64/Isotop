// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The statement that places a model from a file.

use crate::shapes::{Rotation, angle};
use crate::{EntityPart, Mistake, Part, Words, check_name, need};
use glam::{Mat3, Vec3};
use map_api::*;

pub(crate) fn model(
    map: &mut Map,
    parts: &mut Vec<EntityPart>,
    line: usize,
    words: &mut Words,
) -> Result<(), Mistake> {
    let name = words.word("the name of the model")?;
    check_model_name(name)?;
    let (mut position, mut scale, mut solid, mut entity) = (None, 1.0, Solid::default(), None);
    let (mut turn, mut pitch, mut roll) = (0.0, 0.0, 0.0);
    while let Some(option) = words.next() {
        match option {
            "at" => position = Some(words.point("at")?),
            "turn" => turn = angle(words, "turn")?,
            "pitch" => pitch = angle(words, "pitch")?,
            "roll" => roll = angle(words, "roll")?,
            "scale" => scale = words.number("scale", MIN_SCALE, MAX_SCALE)?,
            "solid" => {
                let wanted = words.word("solid")?;
                let found = Solid::ALL.into_iter().find(|s| s.name() == wanted);
                solid = found.ok_or("solid must be hull, box or none")?;
            }
            "entity" => entity = Some(words.text("the name of the entity")?),
            _ => {
                return Err(Mistake::new(
                    format!("a model has no {option:?}"),
                    "a model has its name, at, turn, pitch, roll, scale, solid and entity",
                ));
            }
        }
    }
    let position = need(position, "at")?;
    if map.models.len() == MAX_MODELS {
        return Err("too many models".into());
    }
    let rotation = Rotation::degrees(turn, pitch, roll);
    if let Some(entity) = entity {
        parts.push(EntityPart {
            line,
            entity,
            what: Part::Model(map.models.len()),
        });
    }
    map.models.push(PlacedModel {
        line: Some(line),
        name: name.into(),
        position,
        rotation: Mat3::from_cols_array_2d(&Vec3::AXES.map(|axis| rotation.apply(axis).into())),
        scale,
        solid,
        mover: None,
        shape: None,
        brushes: Vec::new(),
    });
    Ok(())
}

/// Folders and a file, such as `furniture/chair`.
pub(crate) fn check_model_name(name: &str) -> Result<(), Mistake> {
    if name.len() > MAX_MODEL_NAME {
        return Err(format!("the name of a model has up to {MAX_MODEL_NAME} letters").into());
    }
    if name.ends_with(".glb") || name.ends_with(".blend") || name.starts_with("models/") {
        return Err(Mistake::new(
            format!("the name of a model has no folder models and no ending, but is {name:?}"),
            "write chair for models/chair.glb",
        ));
    }
    for part in name.split('/') {
        if part.is_empty() {
            return Err(format!("the name of the model {name:?} has an empty part").into());
        }
        check_name("a model", part)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    const START: &str = "isotope-map 1\nspawn at 0 0 0\n";

    fn with(lines: &str) -> Result<Map, MapError> {
        parse(format!("{START}{lines}").as_bytes())
    }

    #[test]
    fn a_model_has_a_place_and_a_shape_to_bump_into() {
        let map = with("model barrel at 1 2 3").unwrap();
        let [model] = &map.models[..] else {
            panic!("{} models", map.models.len());
        };
        assert_eq!((model.line, &*model.file()), (Some(3), "models/barrel.glb"));
        assert_eq!(model.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(
            (model.scale, model.solid, model.mover),
            (1.0, Solid::Hull, None)
        );
        assert_eq!(model.rotation, Mat3::IDENTITY);

        let map = with("model a/b_c at 0 0 0 turn 90 scale 2 solid none").unwrap();
        let model = &map.models[0];
        assert_eq!(model.file(), "models/a/b_c.glb");
        assert_eq!(model.solid, Solid::None);
        let end = model.transform().transform_point3(Vec3::X);
        assert!(end.abs_diff_eq(Vec3::Y * 2.0, 1e-5), "{end}");
    }

    #[test]
    fn a_model_turns_as_a_shape_does() {
        let angles = "turn 30 pitch 40 roll 50";
        let map = with(&format!(
            "box min -1 -1 -1 max 1 1 1 texture a {angles}\nmodel a at 0 0 0 {angles}"
        ))
        .unwrap();
        let place = map.models[0].transform();
        for face in map.brushes[0].faces() {
            let way = place.inverse().transform_vector3(face.plane.normal);
            assert!(way.abs().max_element() > 0.9999, "{way}");
        }
    }

    #[test]
    fn a_model_can_belong_to_an_entity() {
        let map = with("model leaf at 0 0 0 entity gate\nentity door name gate").unwrap();
        assert_eq!(map.models[0].mover, Some(0));
        assert_eq!((map.movers.len(), map.movers[0].entity), (1, 0));
        assert!(map.movers[0].brushes.is_empty());
        let error = with("model leaf at 0 0 0 entity gate").unwrap_err();
        assert_eq!(error.line, Some(3));
        assert_eq!(error.message, "no entity has the name \"gate\"");
    }

    #[test]
    fn mistakes_are_explained() {
        for (line, message) in [
            ("model", "the name of the model is missing"),
            ("model a", "at is missing"),
            ("model a at 0 0 0 size 2", "a model has no \"size\""),
            (
                "model a at 0 0 0 scale 0",
                "scale must be from 0.01 to 100, not 0",
            ),
            (
                "model a at 0 0 0 solid yes",
                "solid must be hull, box or none",
            ),
            (
                "model models/a.glb at 0 0 0",
                "the name of a model has no folder models and no ending, but is \"models/a.glb\"",
            ),
            (
                "model a//b at 0 0 0",
                "the name of the model \"a//b\" has an empty part",
            ),
            (
                "model ../a at 0 0 0",
                "the name of a model has up to 64 letters, digits, - and _",
            ),
        ] {
            let error = with(line).unwrap_err();
            assert_eq!(error.message, message);
            assert_eq!(error.line, Some(3), "{line}");
        }
        assert!(with(&"model a at 0 0 0\n".repeat(MAX_MODELS)).is_ok());
        let error = with(&"model a at 0 0 0\n".repeat(MAX_MODELS + 1)).unwrap_err();
        assert_eq!(error.message, "too many models");
    }

    #[test]
    fn the_box_around_a_turned_model_is_upright() {
        let mut map = with("model a at 5 0 0 turn 90 scale 2").unwrap();
        map.models[0].shape = Some(std::sync::Arc::new(ModelShape {
            min: Vec3::ZERO,
            max: Vec3::new(3.0, 1.0, 1.0),
            opaque: Vec::new(),
        }));
        let (min, max) = map.models[0].bounds();
        assert!(min.abs_diff_eq(Vec3::new(3.0, 0.0, 0.0), 1e-5), "{min}");
        assert!(max.abs_diff_eq(Vec3::new(5.0, 6.0, 2.0), 1e-5), "{max}");
    }
}
