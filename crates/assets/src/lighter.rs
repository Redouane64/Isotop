// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Versions of a model for places far away. They are an asset of their own, so that
//! servers, which show nothing, never make them.

use crate::rest::Rest;
use crate::{Asset, Mesh, Model, Skeleton};

/// What stands before the ending of a file with such a version, the less light one first.
const SUFFIXES: [&str; 2] = [".far", ".farthest"];

/// Two versions of a model with fewer triangles. They show its textures and follow its
/// skeleton, so they can be read only together with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Lighter([LighterVersion; 2]);

/// The meshes of a model with fewer triangles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LighterVersion {
    /// Empty if there is no such version, because it would look different or save too
    /// little.
    pub meshes: Vec<Mesh>,
    /// How different it looks: how far its outline would have to be from that of the model
    /// for it, as a share of the longest side of the model. Times how many pixels that side
    /// has in a picture, this is how many pixels the outline seems to move.
    pub change: f32,
}

impl LighterVersion {
    pub fn triangles(&self) -> usize {
        self.meshes.iter().map(|mesh| mesh.triangles.len()).sum()
    }

    fn check(&self, before: usize, model: &Model) -> Result<(), String> {
        // Without any triangle, the model would disappear.
        if !(1..before).contains(&self.triangles()) {
            return Err("has too many triangles, or none".into());
        }
        let shapes = self.meshes.iter().flat_map(|mesh| &mesh.shapes);
        Model::check_offsets(shapes.map(Vec::len).sum()).map_err(|mistake| mistake.message)?;
        for mesh in &self.meshes {
            let fits = mesh.check(model.textures.len(), model.skeleton.as_ref());
            fits.map_err(|mistake| mistake.message)?;
        }
        Ok(())
    }
}

impl Lighter {
    /// First the one for a model that is far away, and then the one for the farthest. Each
    /// has fewer triangles than the one before. An empty one stands for none.
    pub fn new(versions: [LighterVersion; 2]) -> Self {
        Self(versions)
    }

    /// Without any version.
    pub fn none() -> Self {
        Self::new([LighterVersion::default(), LighterVersion::default()])
    }

    /// The versions, if they belong to this model. Nothing else gives them, because drawing
    /// those of another model could reach for textures and bones that it doesn't have.
    /// Looks at every point, so ask once for each model that was loaded.
    ///
    /// Without one of them, use the one before, or else the model.
    pub fn of(&self, model: &Model) -> [Option<&LighterVersion>; 2] {
        let mut before = model.triangles();
        self.0.each_ref().map(|version| {
            if version.meshes.is_empty() {
                return None;
            }
            if let Err(error) = version.check(before, model) {
                tracing::warn!(error, "a lighter version does not fit its model");
                return None;
            }
            before = version.triangles();
            Some(version)
        })
    }
}

/// The files with which an artist replaces the lighter versions of a model:
/// `models/chair.far.glb` and `models/chair.farthest.glb` for `models/chair.glb`. They are
/// whole models with their own textures. `None` if the file is such a version itself.
pub fn lighter_files(file: &str) -> Option<[String; 2]> {
    if heavier_file(file).is_some() {
        return None;
    }
    let (name, ending) = file.rsplit_once('.')?;
    Some(SUFFIXES.map(|suffix| format!("{name}{suffix}.{ending}")))
}

/// The other way round: `models/chair.glb` for `models/chair.far.glb`. `None` if the file
/// is no lighter version.
pub fn heavier_file(file: &str) -> Option<String> {
    let (name, ending) = file.rsplit_once('.')?;
    let name = SUFFIXES.iter().find_map(|suffix| name.strip_suffix(suffix));
    let name = name.filter(|name| !name.is_empty() && !name.ends_with('/'))?;
    Some(format!("{name}.{ending}"))
}

impl Asset for Lighter {
    const KIND: &'static str = "lighter model";
    const FORMAT: u32 = 1;
    /// The source is the file of the model. Both versions together have fewer triangles
    /// than two of the largest models, and no pictures.
    const MAX_FILE_BYTES: usize = Model::MAX_FILE_BYTES;

    /// Whether the points have bones, the number of shapes, and for each version how far it
    /// is from the model, and its meshes.
    fn encode(&self) -> Vec<u8> {
        let mut meshes = self.0.iter().flat_map(|version| &version.meshes);
        let first = meshes.next();
        let has_bones = first.is_some_and(|mesh| !mesh.skins.is_empty());
        let shapes = first.map_or(0, |mesh| mesh.shapes.len()) as u32;
        let mut bytes = vec![has_bones.into()];
        bytes.extend(shapes.to_le_bytes());
        for version in &self.0 {
            bytes.extend(version.change.to_le_bytes());
            Mesh::encode_all(&version.meshes, &mut bytes);
        }
        bytes
    }

    /// `of` checks the rest, because that takes the model.
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut rest = Rest(bytes);
        let has_bones = match rest.take(1, 1)? {
            [0] => false,
            [1] => true,
            _ => return Err("does not say whether it has bones".into()),
        };
        let shapes = match (has_bones, rest.number()?) {
            (false, 0) => None,
            (true, shapes) if shapes <= Skeleton::MAX_SHAPES => Some(shapes),
            _ => return Err("has shape keys that are not allowed".into()),
        };
        let mut version = || {
            let [[change]] = rest.floats::<1>(1)?[..] else {
                return Err("ends too early".into());
            };
            if !(0.0..=f32::MAX).contains(&change) {
                return Err("has a change that is not allowed".to_owned());
            }
            let meshes = Mesh::decode_all(shapes, &mut rest)?;
            Ok(LighterVersion { meshes, change })
        };
        let versions = [version()?, version()?];
        match rest.0.is_empty() {
            true => Ok(Self::new(versions)),
            false => Err("goes on after its end".into()),
        }
    }

    /// Then the model itself is used.
    fn placeholder() -> Self {
        Self::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Offset, Shape, Skin};

    /// A cube on one bone with one shape key, and versions of 6 and 2 of its 12 triangles.
    fn example() -> (Model, Lighter) {
        let mut model = Model::placeholder();
        model.limit(4);
        let mut skeleton = Skeleton::still();
        skeleton.shapes = vec![Shape {
            name: "up".into(),
            rest: 0.0,
        }];
        model.skeleton = Some(skeleton);
        let mesh = &mut model.meshes[0];
        mesh.skins = vec![Skin::one(0); mesh.points.len()];
        mesh.shapes = vec![vec![Offset {
            point: 1,
            position: [0.0, 0.0, 1.0],
            normal: [0.0; 3],
        }]];
        let version = |triangles: usize, change| {
            let mut mesh = model.meshes[0].clone();
            mesh.triangles.truncate(triangles);
            mesh.points.truncate(triangles * 2);
            mesh.skins.truncate(triangles * 2);
            LighterVersion {
                meshes: vec![mesh],
                change,
            }
        };
        let lighter = Lighter::new([version(6, 0.25), version(2, 0.5)]);
        let Model {
            meshes,
            textures,
            skeleton,
        } = model;
        (Model::new(meshes, textures, skeleton).unwrap(), lighter)
    }

    #[test]
    fn an_engine_file_holds_both_versions() {
        let (model, lighter) = example();
        for lighter in [lighter, Lighter::none()] {
            let bytes = lighter.encode();
            assert_eq!(Lighter::decode(&bytes).as_ref(), Ok(&lighter));
            for end in 0..bytes.len() {
                assert!(Lighter::decode(&bytes[..end]).is_err(), "{end}");
            }
            assert!(Lighter::decode(&[&bytes[..], &[0]].concat()).is_err());
        }
        assert_eq!(Lighter::none().of(&model), [None, None]);
    }

    #[test]
    fn only_versions_that_fit_the_model_are_given() {
        let (model, lighter) = example();
        let triangles = |lighter: &Lighter, model: &Model| {
            let versions = lighter.of(model);
            versions.map(|version| version.map(LighterVersion::triangles))
        };
        assert_eq!(triangles(&lighter, &model), [Some(6), Some(2)]);
        assert_eq!(triangles(&lighter, &model.at_rest()), [None, None]);
        let mut other = model.clone();
        other.textures.clear();
        assert_eq!(triangles(&lighter, &other), [None, None]);
        other = model.clone();
        other.skeleton.as_mut().unwrap().shapes.clear();
        assert_eq!(triangles(&lighter, &other), [None, None]);

        type Damage = fn(&mut Mesh);
        let cases: [Damage; 4] = [
            |mesh| mesh.triangles[1][1] = 12,
            |mesh| mesh.skins[0].bones[0] = 1,
            |mesh| mesh.shapes[0][0].point = 12,
            |mesh| mesh.points[3].position[0] = f32::NAN,
        ];
        for damage in cases {
            let mut lighter = lighter.clone();
            damage(&mut lighter.0[0].meshes[0]);
            assert_eq!(triangles(&lighter, &model), [None, Some(2)]);
        }
        let mut same = lighter.clone();
        same.0[1] = same.0[0].clone();
        assert_eq!(triangles(&same, &model), [Some(6), None]);
        let mut gone = lighter.clone();
        let mesh = &mut gone.0[0].meshes[0];
        (mesh.points, mesh.skins, mesh.triangles) = Default::default();
        mesh.shapes[0].clear();
        assert_eq!(triangles(&gone, &model), [None, Some(2)]);
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        let good = example().1.encode();
        // The bones, the shape keys, and how far the first version is from the model.
        for (at, bytes) in [
            (0, &[2][..]),
            (0, &[0]),
            (1, &513u32.to_le_bytes()),
            (5, &f32::NAN.to_le_bytes()),
            (5, &(-1f32).to_le_bytes()),
            (9, &65u32.to_le_bytes()),
        ] {
            let mut bad = good.clone();
            bad[at..at + bytes.len()].copy_from_slice(bytes);
            assert!(Lighter::decode(&bad).is_err(), "{bytes:?} at {at}");
        }
    }

    #[test]
    fn an_artist_names_versions_after_the_model() {
        let files = lighter_files("models/town/chair.glb").unwrap();
        assert_eq!(
            files,
            [
                "models/town/chair.far.glb",
                "models/town/chair.farthest.glb"
            ]
        );
        for file in files {
            assert_eq!(heavier_file(&file).unwrap(), "models/town/chair.glb");
            assert_eq!(lighter_files(&file), None);
        }
        for file in [
            "models/chair.glb",
            "models/far.glb",
            "models/.far.glb",
            "far",
            "",
        ] {
            assert_eq!(heavier_file(file), None, "{file}");
        }
    }
}
