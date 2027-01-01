// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The models that a map places, such as barrels. Each file is loaded once, however
//! often the map places it.

use crate::air;
use crate::model;
use crate::pictures::{Room, log_refused};
use crate::scene::{STILL, destroy_draws, moved_bounds};
use crate::versions::{Limit, SHARES};
use crate::view::View;
use assets::{
    Assets, Error, Lighter, LighterVersion, Live, Look, Mesh, Model, Motion, Skeleton,
    lighter_files,
};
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
    /// The model of the file, and then those that an artist made for places far away.
    /// Empty if the first is missing or broken.
    bodies: Vec<Body>,
    /// What can be drawn: all of the first body, and then lighter versions.
    versions: Vec<Version>,
    /// Of `versions` after the first.
    limits: Vec<Limit>,
    problem: Option<Error>,
}

/// A model with textures, and with a skeleton if something plays.
struct Body {
    model: Arc<Model>,
    /// For each of `PropFile::plays`. `None` where it stands still.
    acts: Vec<Option<Act>>,
    /// The corners of the box around it at rest.
    rest: [Vec3; 2],
    /// The bones at rest, for places that stand still beside some that move.
    still: Vec<Mat4>,
}

struct Version {
    /// Index into `PropLook::bodies`.
    body: usize,
    /// Drawn instead of those of the body, with its textures and its skeleton.
    meshes: Option<Vec<Mesh>>,
    triangles: usize,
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

impl Body {
    fn new(model: &Arc<Model>, acts: Vec<Option<Act>>) -> Self {
        let rest = at_rest(model).bounds().map(Vec3::from);
        let model = match acts.iter().all(Option::is_none) {
            true => at_rest(model),
            false => model.clone(),
        };
        let skeleton = model.skeleton.as_ref();
        Self {
            still: skeleton.map_or_else(|| model::still(&model), |s| s.matrices(None, 0.0)),
            model,
            acts,
            rest,
        }
    }

    /// The corners of a box that it stays in at this place.
    fn bounds(&self, place: &Place) -> [Vec3; 2] {
        let act = self.acts.get(place.act).and_then(Option::as_ref);
        act.map_or(self.rest, |act| act.bounds)
    }

    /// One that an artist made for places far away. Its animations move its own skeleton.
    /// Places stand still where those of the whole model do.
    fn far(model: &Arc<Model>, plays: &[Plays], whole: &Body) -> Self {
        let acts = plays.iter().zip(&whole.acts);
        let acts = acts.map(|(plays, act)| act.as_ref().and_then(|_| Act::new(model, plays)));
        Self::new(model, acts.collect())
    }

    fn texture_bytes(&self) -> usize {
        let textures = self.model.textures.iter();
        textures.map(|texture| texture.rgba.len()).sum()
    }
}

/// Nothing of it can move any more.
fn at_rest(model: &Arc<Model>) -> Arc<Model> {
    match &model.skeleton {
        Some(_) => Arc::new(model.at_rest()),
        None => model.clone(),
    }
}

/// Where it stands still like `body`, which shows `model`.
fn lighter_meshes(version: &LighterVersion, model: &Model, body: &Body) -> Vec<Mesh> {
    let meshes = version.meshes.clone();
    if model.skeleton.is_none() || body.model.skeleton.is_some() {
        return meshes;
    }
    let posed = Model {
        meshes,
        textures: Vec::new(),
        skeleton: model.skeleton.clone(),
    };
    posed.at_rest().meshes
}

impl PropLook {
    fn load(name: &str, plays: &[Plays], assets: &Assets) -> Self {
        // Kept until the end, or `usable` would load it again.
        let file = assets.load::<Model>(name);
        let mut look = Self {
            bodies: Vec::new(),
            versions: Vec::new(),
            limits: Vec::new(),
            problem: file.problem(),
        };
        if let Some(model) = animations::usable(name, assets) {
            let acts = plays.iter().map(|plays| Act::new(&model, plays));
            look.add(Body::new(&model, acts.collect()));
            look.add_lighter(name, &model, plays, assets);
        }
        look
    }

    fn add(&mut self, body: Body) {
        self.versions.push(Version {
            body: self.bodies.len(),
            meshes: None,
            triangles: body.model.triangles(),
        });
        self.bodies.push(body);
    }

    /// Adds the lighter versions of `model`. One that an artist made replaces the one that
    /// was made from the model.
    fn add_lighter(&mut self, name: &str, model: &Arc<Model>, plays: &[Plays], assets: &Assets) {
        let Some(files) = lighter_files(name) else {
            return;
        };
        let own = files.map(|file| animations::usable(&file, assets));
        // A program can do without what makes them.
        let needs_more = own.iter().any(Option::is_none) && assets.can_make::<Lighter>(name);
        let made = needs_more.then(|| assets.load::<Lighter>(name).get());
        let made = made.as_ref().map_or([None; 2], |made| made.of(model));
        for ((own, made), share) in own.into_iter().zip(made).zip(SHARES) {
            let mut change = 0.0;
            if let Some(own) = own {
                self.add(Body::far(&own, plays, &self.bodies[0]));
            } else if let Some(version) = made
                && self
                    .versions
                    .last()
                    .is_some_and(|v| version.triangles() < v.triangles)
            {
                change = version.change;
                self.versions.push(Version {
                    body: 0,
                    meshes: Some(lighter_meshes(version, model, &self.bodies[0])),
                    triangles: version.triangles(),
                });
            } else {
                continue;
            }
            self.limits.push(Limit { share, change });
        }
    }

    fn texture_bytes(&self) -> usize {
        self.bodies.iter().map(Body::texture_bytes).sum()
    }

    fn meshes<'a>(&'a self, version: &'a Version) -> &'a [Mesh] {
        let meshes = version.meshes.as_ref();
        meshes.unwrap_or_else(|| &self.bodies[version.body].model.meshes)
    }

    /// What one of its places plays. `None` if that stands still.
    fn act(&self, place: &Place) -> Option<&Act> {
        self.bodies.first()?.acts.get(place.act)?.as_ref()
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
    /// What the textures of each of `looks` need.
    bytes: Vec<usize>,
    /// In the order of the map, up to the first that has no room.
    places: Vec<Place>,
}

impl Props {
    /// Loads nothing yet.
    pub fn new(map: &Map) -> Self {
        let mut props = Self {
            files: Vec::new(),
            looks: Vec::new(),
            bytes: Vec::new(),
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
        let bytes = look.get().texture_bytes();
        self.looks.push(look);
        self.bytes.push(bytes);
        Some(bytes)
    }

    /// How many triangles each place draws in full detail, in the order of `Map::models`.
    pub fn triangles(&self) -> impl Iterator<Item = usize> {
        let looks = self.looks.iter().map(|look| look.get());
        let triangles =
            looks.map(|look| look.versions.first().map_or(0, |version| version.triangles));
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
    name: String,
    /// Which version of it is shown.
    look: (Live<PropLook>, u64),
    /// The newest version whose textures had no room, or 0.
    refused: u64,
    /// What the textures that are shown need.
    bytes: usize,
    shown: Arc<PropLook>,
    /// For each of `PropLook::versions`, at the origin. Nothing without a model.
    draws: Vec<Vec<Draw<'static>>>,
    /// The average color of the points of what `ShownProps::paint` returns.
    color: [f32; 4],
    /// For each of `PropLook::bodies` and of its `acts`, where it is at
    /// `ShownProps::time`, once someone has seen that.
    posed: Vec<Vec<OnceCell<Posed>>>,
    /// The same for each of `PropLook::versions`, from `model::shaped`: bones are the same
    /// for all versions of a body, but points are not.
    vertices: Vec<Vec<OnceCell<Vec<Vec<ModelVertex>>>>>,
}

/// A model at one moment of its animations.
struct Posed {
    bones: Vec<Mat4>,
    /// How much of each shape shows.
    shapes: Vec<f32>,
    looks: Vec<Look>,
}

impl Posed {
    fn new(skeleton: &Skeleton, motion: &Motion, time: Duration) -> Self {
        let pose = motion.pose(skeleton, time.as_secs_f64());
        Self {
            bones: pose.matrices(skeleton),
            shapes: pose.shapes().to_vec(),
            looks: pose.looks().to_vec(),
        }
    }
}

impl ShownFile {
    /// Where a version is at this time, and its moved points. `None` if it stands still.
    fn posed(
        &self,
        version: usize,
        place: &Place,
        time: Duration,
    ) -> Option<(&Posed, &[Vec<ModelVertex>])> {
        let shown = &self.shown.versions[version];
        let body = &self.shown.bodies[shown.body];
        let skeleton = body.model.skeleton.as_ref()?;
        let act = body.acts[place.act].as_ref()?;
        let posed = &self.posed[shown.body][place.act];
        let posed = posed.get_or_init(|| Posed::new(skeleton, &act.motion, time));
        let vertices = self.vertices[version][place.act].get_or_init(|| {
            model::shaped_meshes(self.shown.meshes(shown), Some(skeleton), &posed.shapes)
        });
        Some((posed, vertices))
    }
}

struct ShownPlace {
    place: Place,
    /// An upright box that it stays in, where the map puts it.
    bounds: (Vec3, Vec3),
    /// The longest side of what it stays in, before it is turned.
    length: f32,
    /// The smallest one around it at rest. Its light is looked up there, so that it
    /// doesn't change with every move.
    rest: (Vec3, Vec3),
    /// There. Looked up when it is first drawn, and again after the light changed.
    light: OnceCell<ModelLight>,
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
        let look_up = || air::model_light(air::light_around(moved_bounds(moved, self.rest), air));
        match moved == Pose::HOME {
            true => *self.light.get_or_init(look_up),
            false => look_up(),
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
    /// `room` counts `props` already.
    pub fn new(
        renderer: &mut dyn Renderer,
        room: &mut Room,
        props: Props,
    ) -> Result<Self, RenderError> {
        let files = props.files.into_iter().zip(props.looks).zip(props.bytes);
        let files = files.map(|((file, look), bytes)| ShownFile {
            name: file.name,
            shown: look.get(),
            look: (look, 0),
            refused: 0,
            bytes,
            draws: Vec::new(),
            color: [1.0; 4],
            posed: Vec::new(),
            vertices: Vec::new(),
        });
        let places = props.places.into_iter().map(|place| ShownPlace {
            place,
            bounds: (Vec3::ZERO, Vec3::ZERO),
            length: 0.0,
            rest: (Vec3::ZERO, Vec3::ZERO),
            light: OnceCell::new(),
        });
        let mut shown = Self {
            files: files.collect(),
            places: places.collect(),
            time: Duration::ZERO,
        };
        shown.refresh(renderer, room)?;
        Ok(shown)
    }

    /// Shows the newest version of every file. One whose textures have no room stays as it was.
    pub fn refresh(
        &mut self,
        renderer: &mut dyn Renderer,
        room: &mut Room,
    ) -> Result<(), RenderError> {
        for (index, file) in self.files.iter_mut().enumerate() {
            let (look, seen) = &mut file.look;
            let mut newest = *seen;
            let Some(new) = look.changed(&mut newest) else {
                continue;
            };
            let bytes = new.texture_bytes();
            if !room.replace(file.bytes, bytes) {
                if file.refused != newest {
                    file.refused = newest;
                    log_refused(&file.name);
                }
                continue;
            }
            (*seen, file.bytes) = (newest, bytes);
            let draws = version_draws(renderer, &new)?;
            if let Some(whole) = new.bodies.first() {
                let places = self.places.iter_mut();
                for shown in places.filter(|shown| shown.place.file == index) {
                    let transform = shown.place.transform;
                    shown.length = length(transform, whole.bounds(&shown.place));
                    // An artist can make the others larger than the model.
                    let all = new.bodies.iter().map(|body| body.bounds(&shown.place));
                    let all = all.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
                    shown.bounds = bounds(transform, all.unwrap_or_default());
                    shown.rest = bounds(transform, whole.rest);
                    shown.light = OnceCell::new();
                }
            }
            // Together, because versions share textures.
            destroy_draws(renderer, &file.draws.concat());
            file.draws = draws;
            let first = new.versions.first().and_then(|v| new.meshes(v).first());
            file.color = first.map_or([1.0; 4], average_color);
            let acts = new.bodies.first().map_or(0, |body| body.acts.len());
            file.posed = new.bodies.iter().map(|_| unknown(acts)).collect();
            file.vertices = new.versions.iter().map(|_| unknown(acts)).collect();
            file.shown = new;
        }
        Ok(())
    }

    /// After the light in the air changed.
    pub fn relight(&mut self) {
        for shown in &mut self.places {
            shown.light = OnceCell::new();
        }
    }

    /// Frees everything that the renderer keeps for them.
    pub fn destroy(&self, renderer: &mut dyn Renderer) {
        for file in &self.files {
            destroy_draws(renderer, &file.draws.concat());
        }
    }

    /// Those that have to be drawn, where their movers are, and in which version a view
    /// shows them. Without a view, that is the whole model. `may_show` gets the box around
    /// each. What is gone or broken is so far away that no view shows it.
    fn visible(
        &self,
        view: Option<&View>,
        movers: &[Pose],
        may_show: impl Fn((Vec3, Vec3)) -> bool,
    ) -> impl Iterator<Item = (&ShownFile, &ShownPlace, Pose, usize)> {
        let places = self.places.iter().enumerate();
        places.filter_map(move |(index, shown)| {
            let file = &self.files[shown.place.file];
            let moved = shown.moved(movers);
            let bounds = shown.bounds(moved);
            if file.draws.is_empty() || !may_show(bounds) {
                return None;
            }
            let limits = &file.shown.limits;
            let version = view.map(|view| view.version(index, limits, shown.length, bounds));
            Some((file, shown, moved, version.unwrap_or(0)))
        })
    }

    /// Forgets the poses of another time.
    pub fn set_time(&mut self, time: Duration) {
        if self.time != time {
            self.time = time;
            for file in &mut self.files {
                for posed in file.posed.iter_mut().flatten() {
                    posed.take();
                }
                for vertices in file.vertices.iter_mut().flatten() {
                    vertices.take();
                }
            }
        }
    }

    /// How many poses `draws` has calculated for this time.
    pub fn poses(&self) -> usize {
        let posed = self
            .files
            .iter()
            .flat_map(|file| file.posed.iter().flatten());
        posed.filter(|posed| posed.get().is_some()).count()
    }

    /// Whether the picture changes with time. The same as for `draws`.
    pub fn is_moving(&self, movers: &[Pose], may_show: impl Fn((Vec3, Vec3)) -> bool) -> bool {
        self.visible(None, movers, may_show)
            .any(|(file, shown, ..)| {
                let whole = file.shown.bodies.first();
                let skeleton = whole.and_then(|body| body.model.skeleton.as_ref());
                let act = file.shown.act(&shown.place).zip(skeleton);
                act.is_some_and(|(act, skeleton)| act.motion.is_moving(skeleton))
            })
    }

    /// `time` must be the last one that `set_time` got, and `lights_on` is for `Draw::lights`.
    pub fn draws<'a>(
        &'a self,
        view: Option<&View>,
        movers: &[Pose],
        air: &Air,
        time: Duration,
        may_show: impl Fn((Vec3, Vec3)) -> bool,
        lights_on: impl Fn((Vec3, Vec3)) -> u8,
    ) -> impl Iterator<Item = Draw<'a>> {
        let visible = self.visible(view, movers, may_show);
        visible.flat_map(move |(file, shown, moved, version)| {
            let transform = moved.matrix() * shown.place.transform;
            let posed = file.posed(version, &shown.place, self.time);
            debug_assert!(posed.is_none() || time == self.time, "call set_time first");
            let lights = lights_on(shown.bounds(moved));
            let draws = model::placed(&file.draws[version], transform, shown.light(moved, air));
            let version = &file.shown.versions[version];
            let meshes = file.shown.meshes(version);
            let still = &file.shown.bodies[version.body].still;
            draws
                .zip(meshes)
                .enumerate()
                .map(move |(index, (mut draw, mesh))| {
                    draw.lights = lights;
                    let Some((posed, vertices)) = posed else {
                        return Draw {
                            bones: still,
                            ..draw
                        };
                    };
                    model::show_look(&mut draw.material, mesh, &posed.looks);
                    Draw {
                        bones: &posed.bones,
                        vertices: vertices.get(index).map_or(&[], Vec::as_slice),
                        ..draw
                    }
                })
        })
    }

    /// How many triangles `draws` returns.
    pub fn triangles(
        &self,
        view: Option<&View>,
        movers: &[Pose],
        may_show: impl Fn((Vec3, Vec3)) -> bool,
    ) -> usize {
        let visible = self.visible(view, movers, may_show);
        let triangles = visible.map(|(file, .., version)| file.shown.versions[version].triangles);
        triangles.sum()
    }

    /// What the first mesh of a model shows, a position in `Map::models`. `None` if it
    /// does not show.
    pub fn paint(&self, model: usize) -> Option<Material> {
        let shown = self.places.get(model)?;
        let file = &self.files[shown.place.file];
        let mut material = file.draws.first()?.first()?.material;
        // What shows it has no colors of points.
        if let Material::Model { color, .. } = &mut material {
            *color = std::array::from_fn(|i| color[i] * file.color[i]);
        }
        Some(material)
    }
}

/// Of its points. White if they have none.
fn average_color(mesh: &Mesh) -> [f32; 4] {
    let count = mesh.colors.len().max(1) as f32;
    let share = |i: usize| -> f32 {
        let all = mesh.colors.iter().map(|color| f32::from(color[i]));
        all.sum::<f32>() / 255.0 / count
    };
    match mesh.colors[..] {
        [] => [1.0; 4],
        _ => [0, 1, 2, 3].map(share),
    }
}

fn unknown<T>(count: usize) -> Vec<OnceCell<T>> {
    (0..count).map(|_| OnceCell::new()).collect()
}

/// Hands every version to the renderer, and the textures of each body once.
fn version_draws(
    renderer: &mut dyn Renderer,
    look: &PropLook,
) -> Result<Vec<Vec<Draw<'static>>>, RenderError> {
    let bodies = look.bodies.iter();
    let textures = bodies.map(|body| model::textures(renderer, &body.model));
    let textures = textures.collect::<Result<Vec<_>, _>>()?;
    let versions = look.versions.iter().map(|version| {
        let skeleton = look.bodies[version.body].model.skeleton.as_ref();
        let bones = skeleton.map_or(1, |s| s.bones.len()).min(STILL.len());
        let (meshes, textures) = (look.meshes(version), &textures[version.body]);
        model::mesh_draws(renderer, meshes, textures, skeleton, &STILL[..bones])
    });
    versions.collect()
}

/// The longest side of a box that is moved, turned and scaled.
fn length(place: Mat4, [min, max]: [Vec3; 2]) -> f32 {
    let sides = [place.x_axis, place.y_axis, place.z_axis].map(|side| side.truncate().length());
    (Vec3::from(sides) * (max - min)).max_element()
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

#[cfg(test)]
mod tests {
    use super::*;
    use assets::Asset;

    #[test]
    fn pieces_have_the_average_color_of_their_model() {
        let mut mesh = Model::placeholder().meshes.remove(0);
        assert_eq!(average_color(&mesh), [1.0; 4]);
        mesh.colors = vec![[255, 0, 51, 255], [255, 255, 51, 255]];
        let [red, green, blue, alpha] = average_color(&mesh);
        assert_eq!([red, green, alpha], [1.0, 0.5, 1.0]);
        assert!((blue - 0.2).abs() < 1e-6);
    }
}
