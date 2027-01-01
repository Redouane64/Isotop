// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The models that a map places, such as barrels. Each file is loaded once, however
//! often the map places it.

use crate::air;
use crate::model;
use crate::scene::{STILL, destroy_draws, moved_bounds};
use assets::{Assets, Error, Live, Look, Model, Motion};
use glam::{Mat4, Vec3};
use map_api::{MAX_MODEL_FILES, Map, Plays};
use map_build::Air;
use physics_api::Pose;
use render_api::{Draw, Material, ModelLight, ModelVertex, RenderError, Renderer};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// What a file looks like.
struct PropLook {
    /// `None` if it is missing or broken. Without its skeleton if nothing plays.
    model: Option<Arc<Model>>,
    /// For each of `PropFile::plays`. `None` where it stands still.
    acts: Vec<Option<Act>>,
    /// The bones of `model` at rest, for places that stand still beside some that move.
    still: Vec<Mat4>,
    /// The corners of the box around it at rest.
    rest: [Vec3; 2],
    problem: Option<Error>,
}

/// An animation of a model, or several at once.
struct Act {
    motion: Motion,
    /// The corners of a box that the model stays in, seen from its origin.
    bounds: [Vec3; 2],
}

impl Act {
    fn new(model: &Model, plays: &Plays) -> Option<Self> {
        let skeleton = model.skeleton.as_ref()?;
        let motion = match plays {
            Plays::All => Motion::all(skeleton),
            Plays::Nothing => None,
            Plays::Named(name) => Motion::named(skeleton, name),
        }?;
        let bounds = motion.bounds(model)?.map(Vec3::from);
        Some(Self { motion, bounds })
    }
}

impl PropLook {
    fn load(name: &str, plays: &[Plays], assets: &Assets) -> Self {
        // Kept until the end, or `usable` would load it again.
        let file = assets.load::<Model>(name);
        let model = animations::usable(name, assets);
        let act = |plays| model.as_ref().and_then(|model| Act::new(model, plays));
        let acts: Vec<_> = plays.iter().map(act).collect();
        let stands = acts.iter().all(Option::is_none);
        let rest = model.as_ref().map(|model| match &model.skeleton {
            Some(_) => Arc::new(model.at_rest()),
            None => model.clone(),
        });
        let corners = rest.as_ref().map(|rest| rest.bounds().map(Vec3::from));
        let shown = if stands { rest } else { model };
        Self {
            still: shown.as_ref().map_or_else(Vec::new, |model| {
                let skeleton = model.skeleton.as_ref();
                skeleton.map_or_else(|| model::still(model), |s| s.matrices(None, 0.0))
            }),
            rest: corners.unwrap_or_default(),
            model: shown,
            acts,
            problem: file.problem(),
        }
    }
}

struct PropFile {
    name: String,
    /// What its places play, each once.
    plays: Vec<Plays>,
}

struct Place {
    /// Index into the files.
    file: usize,
    /// Index into `PropFile::plays`.
    act: usize,
    transform: Mat4,
    /// Index into `Map::movers` if it belongs to an entity.
    mover: Option<usize>,
}

/// The files and where they are placed, before a renderer has them.
pub(crate) struct Props {
    files: Vec<PropFile>,
    /// Of the first of `files`, as far as they are loaded.
    looks: Vec<Live<PropLook>>,
    /// In the order of the map, up to the first that has no room.
    places: Vec<Place>,
}

impl Props {
    /// Loads nothing yet.
    pub fn new(map: &Map) -> Self {
        let mut props = Self {
            files: Vec::new(),
            looks: Vec::new(),
            places: Vec::new(),
        };
        let mut known = HashMap::new();
        for placed in &map.models {
            let file = match known.get(&placed.name) {
                Some(file) => *file,
                None if props.files.len() == MAX_MODEL_FILES => {
                    let max = MAX_MODEL_FILES;
                    tracing::warn!(max, "some models don't show, because the map has too many");
                    break;
                }
                None => {
                    props.files.push(PropFile {
                        name: placed.file(),
                        plays: Vec::new(),
                    });
                    known.insert(&placed.name, props.files.len() - 1);
                    props.files.len() - 1
                }
            };
            let plays = &mut props.files[file].plays;
            let act = plays.iter().position(|plays| *plays == placed.plays);
            let act = act.unwrap_or_else(|| {
                plays.push(placed.plays.clone());
                plays.len() - 1
            });
            props.places.push(Place {
                file,
                act,
                transform: placed.transform(),
                mover: placed.mover,
            });
        }
        props
    }

    pub fn files(&self) -> usize {
        self.files.len()
    }

    pub fn loaded(&self) -> usize {
        self.looks.len()
    }

    /// Loads one more file, and returns how many bytes its textures need. `None` once
    /// all are loaded.
    pub fn load_next(&mut self, assets: &Assets) -> Option<usize> {
        let PropFile { name, plays } = self.files.get(self.looks.len())?;
        let (name, plays) = (name.clone(), plays.clone());
        // Another map can show the same file while it plays something else.
        let key = format!("{name}, playing {plays:?}");
        let look = assets.follow(&key, move |assets| PropLook::load(&name, &plays, assets));
        let model = look.get().model.clone();
        self.looks.push(look);
        let textures = model.iter().flat_map(|model| &model.textures);
        Some(textures.map(|texture| texture.rgba.len()).sum())
    }

    /// How many triangles each place draws, in the order of `Map::models`.
    pub fn triangles(&self) -> impl Iterator<Item = usize> {
        let looks = self.looks.iter().map(|look| look.get());
        let triangles = looks.map(|look| look.model.as_ref().map_or(0, |model| model.triangles()));
        let triangles: Vec<usize> = triangles.collect();
        let places = self.places.iter();
        places.map(move |place| triangles.get(place.file).copied().unwrap_or(0))
    }

    /// The files that have a problem, and what it is.
    pub fn problems(&self) -> impl Iterator<Item = (&str, Error)> {
        let files = self.files.iter().zip(&self.looks);
        files.filter_map(|(file, look)| Some((&*file.name, look.get().problem.clone()?)))
    }
}

struct ShownFile {
    /// Which version of it is shown.
    look: (Live<PropLook>, u64),
    shown: Arc<PropLook>,
    /// At the origin. Nothing without a model.
    draws: Vec<Draw<'static>>,
    triangles: usize,
    /// For each of `PropLook::acts`, where it is at `ShownProps::time`, once someone has
    /// seen that.
    posed: Vec<OnceCell<Option<Posed>>>,
}

/// A model at one moment of its animations.
struct Posed {
    bones: Vec<Mat4>,
    /// From `model::shaped`.
    vertices: Vec<Vec<ModelVertex>>,
    looks: Vec<Look>,
}

impl Posed {
    fn new(model: &Model, motion: &Motion, time: Duration) -> Option<Self> {
        let skeleton = model.skeleton.as_ref()?;
        let pose = motion.pose(skeleton, time.as_secs_f64());
        Some(Self {
            bones: pose.matrices(skeleton),
            vertices: model::shaped(model, pose.shapes()),
            looks: pose.looks().to_vec(),
        })
    }
}

impl ShownFile {
    /// What one of its places plays. `None` if that stands still.
    fn act(&self, place: &Place) -> Option<&Act> {
        self.shown.acts.get(place.act)?.as_ref()
    }

    /// Where it is at this time. `None` if it stands still.
    fn posed(&self, place: &Place, time: Duration) -> Option<&Posed> {
        let model = self.shown.model.as_ref()?;
        let act = self.act(place)?;
        let posed = self.posed.get(place.act)?;
        posed
            .get_or_init(|| Posed::new(model, &act.motion, time))
            .as_ref()
    }
}

struct ShownPlace {
    place: Place,
    /// An upright box that it stays in, where the map puts it.
    bounds: (Vec3, Vec3),
    /// The smallest one around it at rest. Its light is looked up there, so that it
    /// doesn't change with every move.
    rest: (Vec3, Vec3),
    /// There. Looked up only once, because the light doesn't move.
    light: ModelLight,
}

impl ShownPlace {
    /// Where its mover is. `movers` is as for `Scene::draws`.
    fn moved(&self, movers: &[Pose]) -> Pose {
        let pose = self.place.mover.and_then(|mover| movers.get(mover));
        pose.copied().unwrap_or_default()
    }

    /// The box around it after it moved.
    fn bounds(&self, moved: Pose) -> (Vec3, Vec3) {
        moved_bounds(moved, self.bounds)
    }

    /// The light where it is after it moved.
    fn light(&self, moved: Pose, air: &Air) -> ModelLight {
        match moved == Pose::HOME {
            true => self.light,
            false => air::model_light(air::light_around(moved_bounds(moved, self.rest), air)),
        }
    }
}

/// The models of a map as a renderer has them.
pub(crate) struct ShownProps {
    files: Vec<ShownFile>,
    places: Vec<ShownPlace>,
    /// That of every `ShownFile::posed`.
    time: Duration,
}

impl ShownProps {
    pub fn new(renderer: &mut dyn Renderer, props: Props, air: &Air) -> Result<Self, RenderError> {
        let files = props.looks.into_iter().map(|look| ShownFile {
            shown: look.get(),
            look: (look, 0),
            draws: Vec::new(),
            triangles: 0,
            posed: Vec::new(),
        });
        let places = props.places.into_iter().map(|place| ShownPlace {
            place,
            bounds: (Vec3::ZERO, Vec3::ZERO),
            rest: (Vec3::ZERO, Vec3::ZERO),
            light: air::model_light(None),
        });
        let mut shown = Self {
            files: files.collect(),
            places: places.collect(),
            time: Duration::ZERO,
        };
        shown.refresh(renderer, air)?;
        Ok(shown)
    }

    /// Shows the newest version of every file.
    pub fn refresh(&mut self, renderer: &mut dyn Renderer, air: &Air) -> Result<(), RenderError> {
        for (index, file) in self.files.iter_mut().enumerate() {
            let (look, seen) = &mut file.look;
            let Some(new) = look.changed(seen) else {
                continue;
            };
            let (mut draws, mut triangles) = (Vec::new(), 0);
            if let Some(model) = &new.model {
                let bones = model.skeleton.as_ref().map_or(1, |s| s.bones.len());
                draws = model::draws(renderer, model, &STILL[..bones.min(STILL.len())])?;
                triangles = model.triangles();
                let around = new.rest;
                let places = self.places.iter_mut();
                for shown in places.filter(|shown| shown.place.file == index) {
                    let act = new.acts.get(shown.place.act).and_then(Option::as_ref);
                    let reach = act.map_or(around, |act| act.bounds);
                    shown.bounds = bounds(shown.place.transform, reach);
                    shown.rest = bounds(shown.place.transform, around);
                    shown.light = air::model_light(air::light_around(shown.rest, air));
                }
            }
            destroy_draws(renderer, &std::mem::replace(&mut file.draws, draws));
            file.triangles = triangles;
            file.posed = new.acts.iter().map(|_| OnceCell::new()).collect();
            file.shown = new;
        }
        Ok(())
    }

    /// Frees everything that the renderer keeps for them.
    pub fn destroy(&self, renderer: &mut dyn Renderer) {
        for file in &self.files {
            destroy_draws(renderer, &file.draws);
        }
    }

    /// Those that have to be drawn, and where their movers are. `may_show` gets the box
    /// around each. What is gone or broken is so far away that no view shows it.
    fn visible(
        &self,
        movers: &[Pose],
        may_show: impl Fn((Vec3, Vec3)) -> bool,
    ) -> impl Iterator<Item = (&ShownFile, &ShownPlace, Pose)> {
        let places = self.places.iter();
        let places = places.map(|shown| {
            let file = &self.files[shown.place.file];
            (file, shown, shown.moved(movers))
        });
        places.filter(move |(file, shown, moved)| {
            !file.draws.is_empty() && may_show(shown.bounds(*moved))
        })
    }

    /// Forgets the poses of another time.
    pub fn set_time(&mut self, time: Duration) {
        if self.time != time {
            self.time = time;
            let posed = self.files.iter_mut().flat_map(|file| &mut file.posed);
            posed.for_each(|posed| drop(posed.take()));
        }
    }

    /// How many poses `draws` has calculated for this time.
    pub fn poses(&self) -> usize {
        let posed = self.files.iter().flat_map(|file| &file.posed);
        posed.filter(|posed| posed.get().is_some()).count()
    }

    /// Whether the picture changes with time. The same as for `draws`.
    pub fn is_moving(&self, movers: &[Pose], may_show: impl Fn((Vec3, Vec3)) -> bool) -> bool {
        self.visible(movers, may_show).any(|(file, shown, _)| {
            let model = file.shown.model.as_ref();
            let skeleton = model.and_then(|model| model.skeleton.as_ref());
            let act = file.act(&shown.place).zip(skeleton);
            act.is_some_and(|(act, skeleton)| act.motion.is_moving(skeleton))
        })
    }

    /// `time` must be the last one that `set_time` got.
    pub fn draws<'a>(
        &'a self,
        movers: &[Pose],
        air: &Air,
        time: Duration,
        may_show: impl Fn((Vec3, Vec3)) -> bool,
    ) -> impl Iterator<Item = Draw<'a>> {
        let visible = self.visible(movers, may_show);
        visible.flat_map(move |(file, shown, moved)| {
            let transform = moved.matrix() * shown.place.transform;
            let posed = file.posed(&shown.place, self.time);
            debug_assert!(posed.is_none() || time == self.time, "call set_time first");
            let draws = model::placed(&file.draws, transform, shown.light(moved, air));
            let meshes = file.shown.model.iter().flat_map(|model| &model.meshes);
            draws
                .zip(meshes)
                .enumerate()
                .map(move |(index, (mut draw, mesh))| {
                    let Some(posed) = posed else {
                        return Draw {
                            bones: &file.shown.still,
                            ..draw
                        };
                    };
                    model::show_look(&mut draw.material, mesh, &posed.looks);
                    Draw {
                        bones: &posed.bones,
                        vertices: posed.vertices.get(index).map_or(&[], Vec::as_slice),
                        ..draw
                    }
                })
        })
    }

    /// How many triangles `draws` returns.
    pub fn triangles(&self, movers: &[Pose], may_show: impl Fn((Vec3, Vec3)) -> bool) -> usize {
        let visible = self.visible(movers, may_show);
        visible.map(|(file, ..)| file.triangles).sum()
    }

    /// What the first mesh of a model shows, a position in `Map::models`. `None` if it
    /// does not show.
    pub fn paint(&self, model: usize) -> Option<Material> {
        let shown = self.places.get(model)?;
        Some(self.files[shown.place.file].draws.first()?.material)
    }
}

/// The smallest upright box around a box that is moved, turned and scaled.
fn bounds(place: Mat4, [min, max]: [Vec3; 2]) -> (Vec3, Vec3) {
    let middle = place.transform_point3((min + max) / 2.0);
    let half = (max - min) / 2.0;
    // Each side of the box adds how far it reaches.
    let sides = [place.x_axis, place.y_axis, place.z_axis].map(|side| side.truncate().abs());
    let half = sides[0] * half.x + sides[1] * half.y + sides[2] * half.z;
    (middle - half, middle + half)
}
