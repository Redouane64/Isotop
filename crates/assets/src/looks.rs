// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Colors and glow that the materials of a model add to its textures, and that
//! animations can change, such as a lamp that blinks.

use crate::rest::Rest;
use crate::skeleton::{check_times, flag, moment, numbers};
use crate::{Mistake, Skeleton};

/// What a material does to its texture. In proportion to light, as in glTF files,
/// and not as pictures have colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Red, green, blue and alpha, from 0 to 1. The texture is multiplied with it.
    pub color: [f32; 4],
    /// Red, green and blue, which show even where there is no light. From 0 to
    /// `MAX_GLOW`, and 1 is as bright as a screen can show.
    pub glow: [f32; 3],
}

/// The look of a material that animations can change.
#[derive(Clone, Debug, PartialEq)]
pub struct MovingLook {
    /// The name of the material in its file. Unique in its skeleton.
    pub material: String,
    /// While no animation changes it.
    pub rest: Look,
}

/// How one part of a look changes during an animation.
#[derive(Clone, Debug, PartialEq)]
pub struct LookTrack {
    /// Which of `Skeleton::looks` it is.
    pub look: u8,
    /// Each value stays until the next one, instead of slowly becoming it.
    pub step: bool,
    /// In seconds from the start of the animation, one for each value.
    pub times: Vec<f32>,
    pub values: LookValues,
}

/// As in `Look`.
#[derive(Clone, Debug, PartialEq)]
pub enum LookValues {
    Color(Vec<[f32; 4]>),
    Glow(Vec<[f32; 3]>),
}

impl Look {
    /// Shows the texture as it is.
    pub const PLAIN: Self = Self {
        color: [1.0; 4],
        glow: [0.0; 3],
    };
    /// More than white still makes a fade start later.
    pub const MAX_GLOW: f32 = 100.0;

    /// Goes this share of the way to another one.
    pub(crate) fn mix(&mut self, other: &Self, share: f32) {
        self.color = between(self.color, other.color, share);
        self.glow = between(self.glow, other.glow, share);
    }

    pub(crate) fn check(&self) -> Result<(), Mistake> {
        check_parts(&self.color, 1.0)?;
        check_parts(&self.glow, Self::MAX_GLOW)
    }

    pub(crate) fn encode(&self, bytes: &mut Vec<u8>) {
        let numbers = self.color.iter().chain(&self.glow);
        bytes.extend(numbers.flat_map(|n| n.to_le_bytes()));
    }

    pub(crate) fn decode(rest: &mut Rest) -> Result<Self, String> {
        Ok(Self {
            color: rest.floats(1)?[0],
            glow: rest.floats(1)?[0],
        })
    }
}

impl LookTrack {
    /// Changes its part to what it is after that many seconds.
    pub(crate) fn apply(&self, seconds: f32, look: &mut Look) {
        let (from, to, share) = moment(&self.times, self.step, seconds);
        match &self.values {
            LookValues::Color(values) => look.color = between(values[from], values[to], share),
            LookValues::Glow(values) => look.glow = between(values[from], values[to], share),
        }
    }

    pub(crate) fn check(&self, looks: usize) -> Result<(), Mistake> {
        if usize::from(self.look) >= looks {
            return Err("has an animation of a material that does not exist".into());
        }
        let count = match &self.values {
            LookValues::Color(values) => {
                check_parts(values.as_flattened(), 1.0)?;
                values.len()
            }
            LookValues::Glow(values) => {
                check_parts(values.as_flattened(), Look::MAX_GLOW)?;
                values.len()
            }
        };
        check_times(&self.times, count)
    }

    pub(crate) fn encode(&self, bytes: &mut Vec<u8>) {
        bytes.extend([self.look, self.step.into(), self.values.kind()]);
        bytes.extend((self.times.len() as u32).to_le_bytes());
        let values = match &self.values {
            LookValues::Color(values) => values.as_flattened(),
            LookValues::Glow(values) => values.as_flattened(),
        };
        let numbers = self.times.iter().chain(values);
        bytes.extend(numbers.flat_map(|n| n.to_le_bytes()));
    }

    pub(crate) fn decode(rest: &mut Rest) -> Result<Self, String> {
        let look = rest.take(1, 1)?[0];
        let step = flag(rest)?;
        let kind = rest.take(1, 1)?[0];
        let count = rest.number()?;
        if count == 0 {
            return Err("has an animation without values".into());
        }
        Ok(Self {
            look,
            step,
            times: numbers(rest, count)?,
            values: match kind {
                0 => LookValues::Color(rest.floats(count)?),
                1 => LookValues::Glow(rest.floats(count)?),
                _ => return Err("has an animation of an unknown kind".into()),
            },
        })
    }
}

impl LookValues {
    pub(crate) const KINDS: usize = 2;

    pub(crate) fn kind(&self) -> u8 {
        match self {
            Self::Color(_) => 0,
            Self::Glow(_) => 1,
        }
    }
}

impl Skeleton {
    /// As many as a model can have materials.
    pub const MAX_LOOKS: usize = crate::Model::MAX_MATERIALS;

    /// Importers call this before they make room for more of them.
    pub fn check_looks(count: usize) -> Result<(), Mistake> {
        match count <= Self::MAX_LOOKS {
            true => Ok(()),
            false => Err(Mistake::with_fix(
                format!(
                    "has more than {} materials that animations change",
                    Self::MAX_LOOKS
                ),
                "use the same material for more of its parts",
            )),
        }
    }

    /// Each of `looks` while no animation changes it, for `Mesh::shown_look`.
    pub fn resting_looks(&self) -> Vec<Look> {
        self.looks.iter().map(|look| look.rest).collect()
    }
}

fn between<const N: usize>(from: [f32; N], to: [f32; N], share: f32) -> [f32; N] {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share)
}

fn check_parts(numbers: &[f32], max: f32) -> Result<(), Mistake> {
    match numbers.iter().all(|n| (0.0..=max).contains(n)) {
        true => Ok(()),
        false => Err(Mistake::with_fix(
            format!("has a material with a color or glow that is not between 0 and {max}"),
            "make its color or its emission weaker",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Animation, Asset, Mesh, Model, Pose, Skin};

    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    const CLEAR_RED: [f32; 4] = [1.0, 0.0, 0.0, 0.5];

    /// The placeholder, which fades to red and lights up at once.
    fn with_looks() -> Model {
        let mut model = Model::placeholder();
        model.limit(4);
        let track = |step, values| LookTrack {
            look: 1,
            step,
            times: vec![0.0, 2.0],
            values,
        };
        let look = |material: &str, glow| MovingLook {
            material: material.into(),
            rest: Look {
                glow,
                ..Look::PLAIN
            },
        };
        let mut skeleton = Skeleton::still();
        skeleton.looks = vec![look("lamp", [0.0; 3]), look("sign", [0.5; 3])];
        skeleton.animations = vec![Animation {
            name: "blink".into(),
            repeats: true,
            events: Vec::new(),
            tracks: Vec::new(),
            shapes: Vec::new(),
            looks: vec![
                track(false, LookValues::Color(vec![[1.0; 4], CLEAR_RED])),
                track(true, LookValues::Glow(vec![[0.0; 3], [9.0; 3]])),
            ],
        }];
        model.skeleton = Some(skeleton);
        let mesh = &mut model.meshes[0];
        mesh.skins = vec![Skin::one(0); mesh.points.len()];
        mesh.look.color = RED;
        mesh.moving_look = Some(1);
        Model::new(model.meshes, model.textures, model.skeleton).unwrap()
    }

    #[test]
    fn colors_and_glow_change_slowly_or_at_once() {
        let model = with_looks();
        let (mesh, skeleton) = (&model.meshes[0], model.skeleton.as_ref().unwrap());
        let still = skeleton.pose(None, 1.0);
        let rest = Look {
            glow: [0.5; 3],
            ..Look::PLAIN
        };
        assert_eq!(still.looks(), [Look::PLAIN, rest]);
        assert_eq!(mesh.shown_look(still.looks()), rest);
        let animation = &skeleton.animations[0];
        assert_eq!(animation.seconds(), 2.0);
        for (seconds, color, glow) in [
            (-1.0, [1.0; 4], [0.0; 3]),
            (1.0, [1.0, 0.5, 0.5, 0.75], [0.0; 3]),
            (2.0, CLEAR_RED, [9.0; 3]),
            (9.0, CLEAR_RED, [9.0; 3]),
        ] {
            let pose = skeleton.pose(Some(animation), seconds);
            assert_eq!(mesh.shown_look(pose.looks()), Look { color, glow });
            assert_eq!(pose.looks()[0], Look::PLAIN);
        }
    }

    #[test]
    fn a_mesh_without_a_moving_look_keeps_its_own() {
        let mut model = with_looks();
        model.meshes[0].moving_look = None;
        let looks = model.skeleton.as_ref().unwrap().resting_looks();
        assert_eq!(model.meshes[0].shown_look(&looks).color, RED);
    }

    #[test]
    fn a_model_at_rest_keeps_the_looks_that_it_has_there() {
        let still = with_looks().at_rest();
        let Model {
            meshes, textures, ..
        } = still.clone();
        assert_eq!(meshes[0].look.glow, [0.5; 3]);
        assert_eq!(meshes[0].moving_look, None);
        assert_eq!(Model::new(meshes, textures, None), Ok(still));
    }

    #[test]
    fn an_action_keeps_the_parts_of_looks_that_it_does_not_change() {
        let skeleton = with_looks().skeleton.unwrap();
        let dark = Look {
            color: [0.0; 4],
            glow: [1.0; 3],
        };
        let body = Pose {
            looks: vec![dark; 2],
            ..skeleton.pose(None, 0.0)
        };
        let mut action = skeleton.animations[0].clone();
        action.looks.truncate(1);
        let mut pose = skeleton.pose(Some(&action), 2.0);
        pose.keep(&body, &action, |_| true);
        let mixed = Look {
            color: CLEAR_RED,
            ..dark
        };
        assert_eq!(pose.looks(), [dark, mixed]);
        pose.mix(&body, 0.5);
        assert_eq!(pose.looks()[1].color, [0.5, 0.0, 0.0, 0.25]);
    }

    #[test]
    fn shared_animations_find_looks_by_their_materials() {
        let lender = with_looks().skeleton.unwrap();
        let mut own = lender.clone();
        own.animations.clear();
        own.looks.reverse();
        own.share(&lender).unwrap();
        let looks: Vec<_> = own.animations[0].looks.iter().map(|t| t.look).collect();
        assert_eq!(looks, [0, 0]);
        own.animations.clear();
        own.looks.remove(0);
        own.share(&lender).unwrap();
        assert!(own.animations[0].looks.is_empty());
    }

    #[test]
    fn an_engine_file_holds_looks() {
        let model = with_looks();
        for model in [model.at_rest(), model] {
            let bytes = model.encode();
            assert_eq!(Model::decode(&bytes).as_ref(), Ok(&model));
            for end in 0..bytes.len() {
                assert!(Model::decode(&bytes[..end]).is_err(), "{end}");
            }
        }
    }

    #[test]
    fn looks_that_make_no_sense_are_refused() {
        type Damage = fn(&mut Mesh, &mut Skeleton);
        let cases: [(Damage, &str); 15] = [
            (|m, _| m.look.color[3] = 1.1, "between 0 and 1"),
            (|m, _| m.look.color[0] = f32::NAN, "between 0 and 1"),
            (|m, _| m.look.glow[2] = -0.1, "between 0 and 100"),
            (|m, _| m.look.glow[2] = 100.1, "between 0 and 100"),
            (|m, _| m.moving_look = Some(2), "does not exist"),
            (|_, s| s.looks.truncate(1), "does not exist"),
            (|_, s| s.looks[0].rest.color[1] = -1.0, "between 0 and 1"),
            (|_, s| s.looks[0].material = "sign".into(), "two materials"),
            (|_, s| s.looks[0].material.clear(), "a name"),
            (
                |_, s| s.looks = vec![s.looks[0].clone(); 65],
                "than 64 materials",
            ),
            (|_, s| s.animations[0].looks[0].look = 2, "does not exist"),
            (|_, s| s.animations[0].looks[1].times[1] = 0.0, "order"),
            (
                |_, s| s.animations[0].looks[1].values = LookValues::Glow(vec![[0.0; 3]]),
                "a time for",
            ),
            (
                |_, s| {
                    let values = vec![[0.0; 3], [f32::INFINITY; 3]];
                    s.animations[0].looks[1].values = LookValues::Glow(values);
                },
                "between 0 and 100",
            ),
            (
                |_, s| {
                    let track = &mut s.animations[0].looks[0];
                    track.times = (0..500_000).map(|n| n as f32 / 200.0).collect();
                    track.values = LookValues::Color(vec![[1.0; 4]; 500_000]);
                },
                "500000 values",
            ),
        ];
        for (damage, expected) in cases {
            let mut model = with_looks();
            damage(&mut model.meshes[0], model.skeleton.as_mut().unwrap());
            let bytes = model.encode();
            let error = Model::new(model.meshes, model.textures, model.skeleton).unwrap_err();
            assert!(error.message.contains(expected), "{error}");
            assert!(Model::decode(&bytes).is_err());
        }
    }

    #[test]
    fn a_part_of_a_look_has_only_one_track() {
        let mut skeleton = with_looks().skeleton.unwrap();
        let looks = &mut skeleton.animations[0].looks;
        looks.push(looks[1].clone());
        let error = skeleton.check().unwrap_err();
        assert!(error.message.contains("two ways"), "{error}");
        // Each needs its place in memory, even with a single value.
        let looks = &mut skeleton.animations[0].looks;
        *looks = vec![looks[0].clone(); 129];
        let mut bytes = Vec::new();
        skeleton.encode(&mut bytes);
        let error = Skeleton::decode(1, &mut Rest(&bytes)).unwrap_err();
        assert!(error.contains("too many parts"), "{error}");
    }
}
