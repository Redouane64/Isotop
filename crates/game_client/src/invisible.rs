// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds what the client knows but nobody sees, for the debugging views of the engine.

use crate::ongoing::Humming;
use crate::outlines;
use animations::Ground;
use debug_shapes::{
    COLLISION, Color, HITBOXES, LIGHTS, PATHS, SKELETONS, SOUNDS, Shape, TRIGGERS, is_on, keep,
};
use game_shared::Figure;
use glam::Vec3;
use hitboxes::Body;
use map_api::{Brush, Force, Light, Liquid, Map, NamedPath, Volume, VolumeKind};
use physics_api::{PlayerState, Pose};
use std::f32::consts::TAU;
use std::f64::consts::PI;
use std::time::Duration;
use world::SoundArea;

/// A moment of the game.
pub struct Moment<'a> {
    pub map: &'a Map,
    /// Where the movers of the map are. They are where the map puts them if this ends early.
    pub movers: &'a [Pose],
    /// The share of its light that each lamp gives, as `Session::lamps` has it.
    pub lamps: &'a [f32],
    /// How strong what each entity switches is, as `Session::strengths` has it.
    pub strengths: &'a [f32],
    /// The players whose bodies are in the picture.
    pub figures: &'a [Figure],
    pub body: &'a Body,
    /// What is below them, as for `Figure::pose`.
    pub ground: Option<&'a dyn Ground>,
    /// Where the camera is. When there is too much to show, the closest comes first.
    pub eye: Vec3,
}

/// Shapes of one view in one frame, so that all views fit on a board.
const MAX_SHAPES: usize = 400;
/// The same for `COLLISION`, which has the most by far.
const MAX_EDGES: usize = 1500;
const _: () = assert!(MAX_EDGES + 5 * MAX_SHAPES < debug_shapes::MAX_SHAPES);
/// How far away the shapes are whose edges are shown, in metres.
const EDGE_REACH: f32 = 40.0;
/// How close to a lamp one sees where its light ends, in metres.
const NEAR_LAMP: f32 = 6.0;
/// The smallest ball that stands for a lamp, a point of a path or a sound, in metres.
const BALL: f32 = 0.06;
/// How long something is shown that is over at once.
const MOMENT: Duration = Duration::from_secs(2);

const STILL: Color = [90, 220, 255];
const MOVING: Color = [255, 170, 40];
const PLAYER: Color = [120, 255, 120];
const BONE: Color = [255, 255, 255];
const WATER: Color = [60, 130, 255];
const SLIME: Color = [130, 230, 40];
const LAVA: Color = [255, 90, 20];
const LADDER: Color = [255, 220, 60];
const FORCE: Color = [210, 110, 255];
const PATH: Color = [255, 90, 200];
const SOUND: Color = [255, 240, 120];

/// Remembers what takes long to find. Make another one for each map.
#[derive(Default)]
pub struct Invisible {
    solids: Option<Vec<Solid>>,
    paths: Option<Vec<Shape>>,
}

/// Something that players bump into, where the map puts it.
struct Solid {
    /// Position in `Map::movers`.
    mover: Option<usize>,
    min: Vec3,
    max: Vec3,
    edges: Vec<[Vec3; 2]>,
}

impl Invisible {
    /// Draws the views that are on, with `debug_shapes::draw`.
    pub fn draw(&mut self, moment: &Moment) {
        let Moment { map, eye, .. } = *moment;
        if is_on(COLLISION) {
            let solids = self.solids.get_or_insert_with(|| solids(map));
            show(COLLISION, collision(solids, moment).take(MAX_EDGES));
        }
        if is_on(HITBOXES) {
            let shapes = figures(moment).flat_map(|figure| hitboxes(moment, figure));
            show(HITBOXES, shapes.take(MAX_SHAPES));
        }
        if is_on(SKELETONS) {
            let bones = figures(moment).flat_map(|figure| moment.body.bones(figure, moment.ground));
            let lines = bones.map(|[from, to]| Shape::line(from, to).color(BONE).in_front());
            show(SKELETONS, lines.take(MAX_SHAPES));
        }
        if is_on(TRIGGERS) {
            let flows = map.flows();
            let volumes = map.volumes.iter().filter_map(|volume| {
                let pose = volume.mover.and_then(|i| moment.movers.get(i).copied());
                let pose = pose.unwrap_or_default();
                let flow = volume.switch.and_then(|i| flows.binary_search(&i).ok());
                let strength = flow.and_then(|i| moment.strengths.get(i).copied());
                (!pose.is_gone()).then(|| (volume, pose, strength.unwrap_or(1.0)))
            });
            let far = |(volume, pose, _): &(&Volume, Pose, f32)| {
                distance(pose.undo(eye), volume.min, volume.max)
            };
            let volumes = nearest(volumes, far);
            let volumes = volumes.flat_map(|(v, pose, strength)| volume(v, pose, strength));
            show(TRIGGERS, volumes.take(MAX_SHAPES));
        }
        if is_on(LIGHTS) {
            let switched = map.switched();
            let lamps = nearest(&map.lights, |light| light.position.distance(eye));
            let lamps = lamps.flat_map(|light| {
                let position = |entity| switched.binary_search(&entity).ok();
                let share = light.entity.and_then(position);
                lamp(light, share.and_then(|i| moment.lamps.get(i).copied()), eye)
            });
            show(LIGHTS, lamps.take(MAX_SHAPES));
        }
        if is_on(PATHS) {
            let shapes = self.paths.get_or_insert_with(|| paths(map));
            let shapes = nearest(&*shapes, |shape| shape.place().distance(eye));
            show(PATHS, shapes.take(MAX_SHAPES).cloned());
        }
    }
}

/// Shows where a sound begins to play.
pub fn show_sound(sound: &world::Sound) {
    show_sound_at(|| sound.name().into(), sound.place());
}

/// The same for one that no server names.
pub(crate) fn show_sound_at(name: impl FnOnce() -> String, at: Vec3) {
    if is_on(SOUNDS) {
        for shape in [Shape::sphere(at, 2.0 * BALL), Shape::label(at, &name())] {
            keep(SOUNDS, shape.color(SOUND).in_front(), MOMENT);
        }
    }
}

/// Shows the sounds that go on and the areas with a sound or an echo, in this frame.
pub fn show_ongoing(sounds: &[Humming], areas: &[(u32, SoundArea)]) {
    if !is_on(SOUNDS) {
        return;
    }
    let sounds = sounds.iter().filter_map(|humming| {
        let place = humming.place?;
        let ball = Shape::sphere(place, 2.0 * BALL);
        Some([ball, Shape::label(place, humming.sound.name())])
    });
    let sounds = sounds.flatten();
    let areas = areas.iter().flat_map(|(_, area)| {
        let [min, max] = area.corners();
        let echo = (area.echo() > 0.0).then(|| format!("echo {}", area.echo()));
        let texts: Vec<_> = area.sound().into_iter().chain(echo.as_deref()).collect();
        let label = Shape::label((min + max) / 2.0, &texts.join(" "));
        [Shape::cuboid(min, max), label]
    });
    show(
        SOUNDS,
        sounds.chain(areas).map(|s| s.color(SOUND).in_front()),
    );
}

fn show(view: &str, shapes: impl Iterator<Item = Shape>) {
    shapes.for_each(|shape| debug_shapes::draw(view, shape));
}

fn nearest<T>(
    all: impl IntoIterator<Item = T>,
    far: impl Fn(&T) -> f32,
) -> impl Iterator<Item = T> {
    let mut all: Vec<(f32, T)> = all.into_iter().map(|one| (far(&one), one)).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|(_, one)| one)
}

/// From a point to a box.
fn distance(point: Vec3, min: Vec3, max: Vec3) -> f32 {
    point.distance(point.max(min).min(max))
}

fn figures<'a>(moment: &Moment<'a>) -> impl Iterator<Item = &'a Figure> {
    let eye = moment.eye;
    nearest(moment.figures, move |figure| figure.position.distance(eye))
}

/// Everything that the physics gets from the map.
fn solids(map: &Map) -> Vec<Solid> {
    let still = map.brushes.iter().map(|brush| (None, brush));
    let movers = map.movers.iter().enumerate();
    let moving = movers.flat_map(|(i, mover)| mover.brushes.iter().map(move |b| (Some(i), b)));
    let models = map.models.iter();
    let models = models.flat_map(|model| model.brushes.iter().map(|b| (model.mover, b)));
    let all = still.chain(moving).chain(models);
    let solids = all.map(|(mover, brush)| {
        let (min, max) = brush.bounds();
        let edges = edges(brush).collect();
        Solid {
            mover,
            min,
            max,
            edges,
        }
    });
    solids.collect()
}

/// Each edge once. The faces on both sides have it, in opposite directions.
fn edges(brush: &Brush) -> impl Iterator<Item = [Vec3; 2]> {
    let edges = brush.faces().iter().flat_map(|face| {
        let next = face.corners().iter().cycle().skip(1);
        face.corners().iter().zip(next).map(|(a, b)| [*a, *b])
    });
    edges.filter(|[a, b]| a.to_array() < b.to_array())
}

fn collision(solids: &[Solid], moment: &Moment) -> impl Iterator<Item = Shape> {
    // Nobody bumps into a body that lies.
    let players = figures(moment).filter(|figure| figure.limp.is_none());
    let players = players.map(|figure| {
        let player = PlayerState {
            ducked: figure.ducked,
            ..PlayerState::at(figure.position)
        };
        let bounds = player.bounds();
        Shape::cuboid(bounds.min, bounds.max).color(PLAYER)
    });
    let solids = solids.iter().filter_map(|solid| {
        let pose = solid.mover.and_then(|i| moment.movers.get(i).copied());
        let pose = pose.unwrap_or_default();
        // As if the eye had moved instead.
        let middle = pose.pivot() + pose.place();
        let eye = pose.pivot() + pose.turn().inverse() * (moment.eye - middle);
        let far = distance(eye, solid.min, solid.max);
        (!pose.is_gone() && far <= EDGE_REACH).then_some((far, solid, pose))
    });
    let edges = nearest(solids, |(far, ..)| *far).flat_map(|(_, solid, pose)| {
        let color = if solid.mover.is_some() { MOVING } else { STILL };
        let edges = solid.edges.iter();
        edges.map(move |[a, b]| Shape::line(pose.apply(*a), pose.apply(*b)).color(color))
    });
    players.chain(edges)
}

fn hitboxes(moment: &Moment, figure: &Figure) -> Vec<Shape> {
    let places = moment.body.places(figure, moment.ground);
    let boxes = moment.body.hitboxes().iter().zip(places);
    let boxes = boxes.map(|(hitbox, place)| {
        let (scale, turn, _) = place.to_scale_rotation_translation();
        let center = place.transform_point3((hitbox.min + hitbox.max) / 2.0);
        let half = (hitbox.max - hitbox.min) / 2.0 * scale;
        Shape::turned_box(center, half, turn.normalize()).color(outlines::color(hitbox.part))
    });
    boxes.collect()
}

/// Where it is now, and as strong as it is.
fn volume(volume: &Volume, pose: Pose, strength: f32) -> [Shape; 2] {
    let (color, mut text) = match volume.kind {
        VolumeKind::Ladder { .. } => (LADDER, "ladder".into()),
        VolumeKind::Water { liquid, .. } => {
            let color = match liquid {
                Liquid::Water => WATER,
                Liquid::Slime => SLIME,
                Liquid::Lava => LAVA,
            };
            (color, liquid.name().into())
        }
        VolumeKind::Force(force) => (FORCE, what_it_does(&force)),
    };
    if volume.switch.is_some() {
        text += &format!(" {:.0}%", strength * 100.0);
    }
    let space = match pose.is_turned() {
        true => {
            let middle = pose.apply((volume.min + volume.max) / 2.0);
            Shape::turned_box(middle, (volume.max - volume.min) / 2.0, pose.turn())
        }
        false => Shape::cuboid(volume.min + pose.place(), volume.max + pose.place()),
    };
    let label = Shape::label(space.place(), &text);
    [space.color(color), label.color(color)]
}

/// As a map would say it, such as `force push 0 0 28 gravity 0.3`.
fn what_it_does(force: &Force) -> String {
    // Adding 0 turns -0 into 0.
    let short = |number: f32| (number * 100.0).round() / 100.0 + 0.0;
    let mut text = String::from("force");
    let moves = [
        ("push", force.push),
        ("throw", force.throw),
        ("carry", force.carry),
    ];
    for (name, by) in moves {
        if by != Vec3::ZERO {
            let [x, y, z] = by.to_array().map(short);
            text += &format!(" {name} {x} {y} {z}");
        }
    }
    if force.gravity != 1.0 {
        text += &format!(" gravity {}", short(force.gravity));
    }
    text
}

/// `share` is how much of its light a lamp gives that something can change.
fn lamp(light: &Light, share: Option<f32>, eye: Vec3) -> Vec<Shape> {
    let strongest = light.color.max_element();
    let color = match strongest > 0.0 {
        // Light is linear, and colors are not.
        true => (light.color / strongest).to_array(),
        false => [1.0; 3],
    };
    let color = color.map(|part| (part.max(0.0).powf(1.0 / 2.2) * 255.0).round() as u8);
    let faint = color.map(|part| part / 3);
    let text = match share {
        Some(share) => format!("light {:.0}%", share * 100.0),
        None => "light".into(),
    };
    let size = light.size.max(BALL);
    let above = light.position + Vec3::Z * (size + BALL);
    let mut shapes = vec![
        Shape::sphere(light.position, size).color(color),
        Shape::label(above, &text).color(color),
    ];
    if light.position.distance(eye) < NEAR_LAMP {
        shapes.push(Shape::sphere(light.position, light.radius).color(faint));
    }
    if let Some(cone) = light.cone {
        const SIDES: u8 = 8;
        let (right, up) = cone.direction.any_orthonormal_pair();
        let wide = (1.0 - cone.edge * cone.edge).max(0.0).sqrt();
        let end = |side: u8| {
            let (sin, cos) = (f32::from(side) * TAU / f32::from(SIDES)).sin_cos();
            let way = cone.direction * cone.edge + (right * cos + up * sin) * wide;
            light.position + way * light.radius
        };
        for side in 0..SIDES {
            shapes.push(Shape::line(end(side), end(side + 1)).color(faint));
            if side % 2 == 0 {
                shapes.push(Shape::line(light.position, end(side)).color(faint));
            }
        }
    }
    shapes
}

fn paths(map: &Map) -> Vec<Shape> {
    /// Radians between two lines of a bend.
    const STEP: f64 = PI / 12.0;
    let mut shapes = Vec::new();
    for NamedPath { name, path, .. } in &map.paths {
        for part in path.parts() {
            let steps = part.bend.map_or(1.0, |bend| (bend.angle / STEP).ceil());
            let steps = steps.clamp(1.0, 12.0) as u32;
            let length = part.length / f64::from(steps);
            let place = |step| path.at(part.start + length * f64::from(step)).place;
            shapes.extend((0..steps).map(|i| Shape::line(place(i), place(i + 1))));
        }
        let points = path.points();
        shapes.extend(points.iter().map(|point| Shape::sphere(point.place, BALL)));
        if let Some(first) = points.first() {
            shapes.push(Shape::label(first.place + Vec3::Z * 3.0 * BALL, name));
        }
    }
    let shapes = shapes.into_iter();
    shapes.map(|shape| shape.color(PATH).in_front()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::{Bone, Model, Skeleton, Transform};
    use debug_shapes::{Board, Form};
    use glam::{Mat4, Quat};
    use std::f32::consts::FRAC_PI_2;

    const ALL: [&str; 7] = [
        COLLISION, HITBOXES, SKELETONS, TRIGGERS, LIGHTS, PATHS, SOUNDS,
    ];

    fn map(lines: &str) -> Map {
        let floor = "isotope-map 1\nspawn at 0 0 0\nbox min -1 -1 -1 max 1 1 0 texture a\n";
        map_text::parse(format!("{floor}{lines}").as_bytes()).unwrap()
    }

    fn moment<'a>(map: &'a Map, body: &'a Body) -> Moment<'a> {
        Moment {
            map,
            movers: &[],
            lamps: &[],
            strengths: &[],
            figures: &[],
            body,
            ground: None,
            eye: Vec3::Z,
        }
    }

    fn board(view: &str) -> Board {
        let mut board = Board::default();
        board.show([view.into()]);
        board
    }

    /// What a view shows of a moment.
    fn shown(view: &str, moment: &Moment) -> Vec<Shape> {
        let mut board = board(view);
        board.collect(|| Invisible::default().draw(moment));
        assert!(board.shapes().all(|(of, _)| of == view));
        board.shapes().map(|(_, shape)| shape.clone()).collect()
    }

    fn labels(shapes: &[Shape]) -> Vec<&str> {
        let texts = shapes.iter().filter_map(|shape| match &shape.form {
            Form::Label { text, .. } => Some(text.as_str()),
            _ => None,
        });
        texts.collect()
    }

    fn figure(position: Vec3) -> Figure {
        Figure {
            position,
            yaw: 0.5,
            pitch: 0.0,
            ducked: false,
            animations: Vec::new(),
            acting: Vec::new(),
            item: None,
            limp: None,
        }
    }

    #[test]
    fn nothing_is_looked_for_while_no_view_is_on() {
        let (map, body) = (map("path way at 0 0 0 at 1 0 0"), Body::default());
        let mut invisible = Invisible::default();
        Board::default().collect(|| invisible.draw(&moment(&map, &body)));
        assert!(invisible.solids.is_none() && invisible.paths.is_none());
    }

    #[test]
    fn each_edge_is_shown_once_where_its_shape_is_now() {
        let door = "box min 3 0 0 max 4 1 2 texture a entity door\nentity door name door";
        let (map, body) = (map(door), Body::default());
        let at_home = shown(COLLISION, &moment(&map, &body));
        assert_eq!(at_home.len(), 24);
        assert!(at_home[..12].iter().all(|shape| shape.color == STILL));
        assert!(at_home[12..].iter().all(|shape| shape.color == MOVING));

        let quarter = Quat::from_rotation_z(FRAC_PI_2);
        let turned = Pose::new(Vec3::Z, quarter, Vec3::new(3.0, 0.0, 0.0)).unwrap();
        let moved = Moment {
            movers: &[turned],
            ..moment(&map, &body)
        };
        let ends = |shapes: &[Shape]| {
            let ends = shapes.iter().flat_map(|shape| match shape.form {
                Form::Line { from, to } => [from, to],
                _ => panic!("no edge: {shape:?}"),
            });
            let min = ends.clone().reduce(Vec3::min).unwrap();
            (min, ends.reduce(Vec3::max).unwrap())
        };
        let (min, max) = ends(&shown(COLLISION, &moved)[12..]);
        assert!(min.abs_diff_eq(Vec3::new(2.0, 0.0, 1.0), 1e-5), "{min}");
        assert!(max.abs_diff_eq(Vec3::new(3.0, 1.0, 3.0), 1e-5), "{max}");

        let gone = Moment {
            movers: &[Pose::GONE],
            ..moment(&map, &body)
        };
        assert_eq!(shown(COLLISION, &gone), at_home[..12]);
    }

    #[test]
    fn a_large_map_shows_only_what_is_near() {
        let row = (0..300).map(|i| {
            let x = i as f32 / 10.0 + 2.0;
            format!("box min {x} 0 0 max {} 1 1 texture a\n", x + 0.05)
        });
        let far = "box min 50 0 0 max 51 1 1 texture a\n".to_string();
        let map = map(&row.chain([far]).collect::<String>());
        let body = Body::default();
        let mut moment = moment(&map, &body);
        let shapes = shown(COLLISION, &moment);
        assert_eq!(shapes.len(), MAX_EDGES);
        let furthest = |shapes: &[Shape]| {
            let places = shapes.iter().map(|shape| shape.place().x);
            places.reduce(f32::max).unwrap()
        };
        assert!(furthest(&shapes) < 15.0);
        moment.eye.x = -30.0;
        assert!(furthest(&shown(COLLISION, &moment)) < 10.1);
    }

    #[test]
    fn players_have_a_box_and_hitboxes_as_lines_find_them() {
        let (map, body) = (map(""), Body::default());
        let mut ducked = figure(Vec3::X);
        ducked.ducked = true;
        let figures = [figure(Vec3::X * 9.0), ducked];
        let moment = Moment {
            figures: &figures,
            ..moment(&map, &body)
        };
        let shapes = shown(COLLISION, &moment);
        let Form::Box { center, half, .. } = shapes[0].form else {
            panic!("no box: {shapes:?}");
        };
        assert_eq!(center.z + half.z, physics_api::DUCKED_HEIGHT);
        assert_eq!(shapes.len(), 2 + 12);

        let shapes = shown(HITBOXES, &moment);
        assert_eq!(shapes.len(), 2 * body.hitboxes().len());
        // The closer one comes first.
        let places = body.places(&figures[1], None);
        for ((shape, hitbox), place) in shapes.iter().zip(body.hitboxes()).zip(places) {
            let Form::Box {
                center,
                half,
                rotation,
            } = shape.form
            else {
                panic!("no box: {shape:?}");
            };
            let corner = place.transform_point3(hitbox.max);
            assert!(corner.abs_diff_eq(center + rotation * half, 1e-5));
            assert_eq!(shape.color, outlines::color(hitbox.part));
        }
        assert_eq!(shown(SKELETONS, &moment), []);
    }

    #[test]
    fn a_line_goes_from_each_bone_to_its_parent() {
        let bone = |name: &str, parent, z| Bone {
            name: name.into(),
            parent,
            rest: Transform {
                position: Vec3::Z * z,
                scale: Vec3::splat(2.0),
                ..Transform::NONE
            },
            to_bone: Mat4::IDENTITY,
        };
        let bones = vec![
            bone("root", None, 1.0),
            bone("neck", Some(0), 0.25),
            bone("head", Some(1), 0.1),
        ];
        let body = Body::new(&Model {
            meshes: Vec::new(),
            textures: Vec::new(),
            skeleton: Some(Skeleton {
                bones,
                shapes: Vec::new(),
                looks: Vec::new(),
                animations: Vec::new(),
                attachments: Vec::new(),
            }),
        });
        let (map, figures) = (map(""), [figure(Vec3::X)]);
        let moment = Moment {
            figures: &figures,
            ..moment(&map, &body)
        };
        let lines = shown(SKELETONS, &moment);
        assert_eq!(lines.len(), 2);
        for (line, heights) in lines.iter().zip([[1.0, 1.5], [1.5, 1.9]]) {
            let Form::Line { from, to } = line.form else {
                panic!("no line: {line:?}");
            };
            let wanted = heights.map(|z| Vec3::new(1.0, 0.0, z));
            assert!(from.abs_diff_eq(wanted[0], 1e-5) && to.abs_diff_eq(wanted[1], 1e-5));
            assert!(line.in_front);
        }
    }

    #[test]
    fn areas_say_what_they_do() {
        let lines = "water min 0 0 0 max 1 1 1 texture a liquid lava
ladder min 2 0 0 max 3 1 3 facing 0
force min 4 0 0 max 5 1 1 push 0 0 28 gravity 0.3";
        let (map, body) = (map(lines), Body::default());
        let shapes = shown(TRIGGERS, &moment(&map, &body));
        let texts = ["lava", "ladder", "force push 0 0 28 gravity 0.3"];
        assert_eq!(labels(&shapes), texts);
        let ladder = Shape::cuboid(Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 1.0, 3.0));
        assert!(shapes.contains(&ladder.color(LADDER)));
    }

    #[test]
    fn lamps_show_their_color_and_how_much_they_shine() {
        let lines = "light at 0 0 2 radius 5 color 128 0 0
light at 0 0 20 radius 5 entity hall
light at 0 0 30 radius 2 toward 0 0 0 cone 90
entity lamp name hall";
        let (map, body) = (map(lines), Body::default());
        let moment = Moment {
            lamps: &[0.4],
            ..moment(&map, &body)
        };
        let shapes = shown(LIGHTS, &moment);
        assert_eq!(labels(&shapes), ["light", "light 40%", "light"]);
        assert_eq!(shapes[0].color, [255, 0, 0]);
        // Only the closest one shows how far it reaches.
        let radius = Shape::sphere(Vec3::Z * 2.0, 5.0).color([85, 0, 0]);
        assert_eq!(shapes.iter().filter(|shape| **shape == radius).count(), 1);
        let cone: Vec<_> = shapes[7..].iter().map(Shape::place).collect();
        assert_eq!(cone.len(), 12);
        let low = 30.0 - 2.0f32.sqrt();
        assert!(cone.iter().any(|place| (place.z - low).abs() < 1e-4));
        assert!(
            cone.iter()
                .all(|place| place.z > low - 1e-4 && place.z < 30.0)
        );
    }

    #[test]
    fn paths_are_shown_with_their_bends() {
        let way = "path way at 0 0 0 at 9 0 0 radius 4 at 9 9 0";
        let (map, body) = (map(way), Body::default());
        let shapes = shown(PATHS, &moment(&map, &body));
        assert_eq!(labels(&shapes), ["way"]);
        assert!(shapes.iter().all(|shape| shape.in_front));
        let path = &map.paths[0].path;
        let lines = shapes.iter().filter_map(|shape| match shape.form {
            Form::Line { from, to } => Some((from, to)),
            _ => None,
        });
        let length: f32 = lines.clone().map(|(from, to)| from.distance(to)).sum();
        assert!((f64::from(length) - path.length()).abs() < 0.05, "{length}");
        for (from, to) in lines {
            let middle = (from + to) / 2.0;
            let on_path = path.at(path.nearest(middle)).place;
            assert!(on_path.distance(middle) < 0.05);
        }
    }

    #[test]
    fn a_sound_is_shown_for_a_while() {
        let sound = world::Sound::new("bell", Vec3::X, 10.0).unwrap();
        let mut board = board(SOUNDS);
        board.collect(|| show_sound(&sound));
        board.begin(MOMENT / 2);
        let label = Shape::label(Vec3::X, "bell").color(SOUND).in_front();
        assert!(board.shapes().any(|(_, shape)| *shape == label));
        board.begin(MOMENT);
        assert_eq!(board.shapes().count(), 0);
    }

    #[test]
    fn sounds_that_go_on_and_areas_are_shown_while_they_are_there() {
        let sound = world::OngoingSound::new("hum", 5.0, 1.0, 0.0).unwrap();
        let humming = Humming {
            number: 1,
            sound: &sound,
            place: Some(Vec3::X),
            mover: None,
        };
        let corners = [Vec3::ZERO, Vec3::ONE];
        let area = |sound, echo| SoundArea::new(corners, sound, 1.0, echo, 0.0).unwrap();
        let areas = [(2, area(Some("rain"), 0.5)), (3, area(None, 0.25))];
        let mut board = board(SOUNDS);
        board.collect(|| show_ongoing(&[humming], &areas));
        let shapes: Vec<_> = board.shapes().map(|(_, shape)| shape.clone()).collect();
        assert_eq!(labels(&shapes), ["hum", "rain echo 0.5", "echo 0.25"]);
        let around = Shape::cuboid(Vec3::ZERO, Vec3::ONE).color(SOUND).in_front();
        assert!(shapes.contains(&around));
        board.begin(Duration::from_millis(1));
        assert_eq!(board.shapes().count(), 0);
    }

    #[test]
    fn hostile_numbers_end_nothing() {
        let (mut map, body) = (map("light at 0 0 2 radius 5"), Body::default());
        map.lights[0].color = Vec3::NAN;
        map.lights[0].position = Vec3::INFINITY;
        let figures = [figure(Vec3::NAN)];
        let moment = Moment {
            figures: &figures,
            eye: Vec3::NAN,
            ..moment(&map, &body)
        };
        for view in ALL {
            shown(view, &moment);
        }
    }
}
