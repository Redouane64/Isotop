// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows what players never see in the 3D view, such as lights and triggers, and finds
//! it under the pointer.

use super::Ask;
use super::title;
use super::tool::Sight;
use super::views::{ENTITY, LINE, REACH, SELECTED};
use editor_api::{Kind, Line, Mark, Thing, VisibleMarks};
use glam::Vec3;
use map_api::{Force, Map, PlacedModel, VolumeKind};
use project::WindowLayout;
use ui_egui::egui::containers::menu::{MenuConfig, SubMenuButton};
use ui_egui::egui::{
    Checkbox, Color32, FontId, Painter, PopupCloseBehavior, Pos2, Rect, Rgba, RichText, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use world::EntityTypes;

const PLAYER_START: Color32 = Color32::from_rgb(95, 215, 120);
const SUN: Color32 = Color32::from_rgb(255, 210, 90);
const SOUND: Color32 = Color32::from_rgb(200, 140, 255);
const LADDER: Color32 = Color32::from_rgb(70, 205, 195);
const FORCE: Color32 = Color32::from_rgb(190, 235, 60);
const PATH: Color32 = Color32::from_rgb(255, 120, 205);
/// Of a model that can't be shown.
const BROKEN: Color32 = Color32::from_rgb(255, 100, 90);
const SHADOW: Color32 = Color32::from_black_alpha(130);
/// Of the edges of a shape that players bump into but never see.
const UNSEEN: Color32 = Color32::from_rgb(90, 220, 255);

/// Half the width of a mark in points: at first, and far away.
const LARGE: f32 = 9.0;
const SMALL: f32 = 2.5;
/// Up to here a mark is large, in metres. Beyond that, it shrinks like everything else.
const NEAR: f32 = 10.0;
/// Below this size, a mark is only a dot.
const DOT: f32 = 4.5;
/// How much is left of the colour of marks that are far away.
const FAINT: f32 = 0.45;
/// How much of its colour an area has inside.
const INSIDE: f32 = 0.06;

/// The colour of everything but lights, which have their own.
pub fn color(kind: Kind) -> Color32 {
    match kind {
        Kind::Light | Kind::Spotlight | Kind::Sun => SUN,
        Kind::PlayerStart => PLAYER_START,
        Kind::Sound => SOUND,
        Kind::Ladder => LADDER,
        Kind::Force => FORCE,
        Kind::Path => PATH,
        Kind::Model => BROKEN,
        Kind::Area | Kind::Entity => ENTITY,
    }
}

/// Of light, whatever its brightness.
pub fn color_of_light(light: Vec3) -> Color32 {
    let [r, g, b] = (light / light.max_element().max(1e-6)).to_array();
    Rgba::from_rgb(r, g, b).into()
}

/// What people read about a model that can't be shown.
pub fn missing(model: &PlacedModel) -> String {
    format!("{} is missing or broken", model.file())
}

/// What people call a force, and where it moves things.
fn force(force: &Force) -> (&'static str, Option<Vec3>) {
    let ways = [
        ("jump pad", force.throw),
        ("wind", force.push),
        ("conveyor", force.carry),
    ];
    let first = ways.into_iter().find(|(_, way)| *way != Vec3::ZERO);
    first.map_or(("gravity", None), |(name, way)| (name, way.try_normalize()))
}

/// Those of the open map, and which of them people hide.
#[derive(Default)]
pub struct Marks {
    /// All of them.
    pub are_hidden: bool,
    /// Those that stay hidden when the others are shown.
    hidden: Vec<Kind>,
    all: Vec<Shown>,
    /// The edges of the shapes that the map calls `unseen`, where it puts them. Nothing
    /// else shows them in the 3D view. A click between them selects the shape.
    unseen: Vec<[Vec3; 2]>,
}

/// A mark with everything that does not change while the camera moves.
struct Shown {
    mark: Mark,
    kind: Kind,
    color: Color32,
    /// Where it shines or looks.
    toward: Option<Vec3>,
    name: String,
    /// The outline of an area, or a whole path.
    edges: Vec<[Vec3; 2]>,
}

/// A mark on the screen.
struct Seen<'a> {
    shown: &'a Shown,
    color: Color32,
    /// Its middle, unless that is out of view.
    at: Option<Pos2>,
    distance: f32,
    size: f32,
    edges: Vec<[Pos2; 2]>,
}

impl Marks {
    /// As a project keeps it. Kinds from another version are left out.
    pub fn new(kept: Option<&WindowLayout>) -> Self {
        let is_hidden = |kind: &Kind| {
            let mut names = kept.into_iter().flat_map(|kept| &kept.hidden_marks);
            names.any(|name| name == kind.name())
        };
        Self {
            are_hidden: kept.is_some_and(|kept| kept.hides_marks),
            hidden: Kind::ALL.into_iter().filter(is_hidden).collect(),
            all: Vec::new(),
            unseen: Vec::new(),
        }
    }

    /// Adds what the project keeps of this.
    pub fn keep(&self, layout: WindowLayout) -> WindowLayout {
        let hidden = self.hidden.iter().map(|kind| kind.name().into());
        WindowLayout {
            hides_marks: self.are_hidden,
            hidden_marks: hidden.collect(),
            ..layout
        }
    }

    /// A menu inside of another one, with the switches.
    pub fn menu(&mut self, ui: &mut Ui, asks: &mut Vec<Ask>) {
        // So that several can be changed at once.
        let stays = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let menu = SubMenuButton::new("Invisible things").config(stays);
        let (button, _) = menu.ui(ui, |ui| {
            let mut are_shown = !self.are_hidden;
            let all = self.show_marks();
            let switch = Checkbox::new(&mut are_shown, all.name);
            all.show(ui, switch, asks);
            ui.separator();
            ui.add_enabled_ui(are_shown, |ui| {
                for kind in Kind::ALL {
                    let mut is_shown = !self.hidden.contains(&kind);
                    let text = RichText::new(kind.name()).color(color(kind));
                    let hint = "Shows the marks of this kind in the 3D view";
                    let line = ui.checkbox(&mut is_shown, text).on_hover_text(hint);
                    let line = line.on_disabled_hover_text("Tick Show marks first");
                    if line.changed() {
                        match is_shown {
                            true => self.hidden.retain(|other| *other != kind),
                            false => self.hidden.push(kind),
                        }
                    }
                }
            });
        });
        button.on_hover_text("Chooses which marks of lights, triggers and the like are shown");
    }

    /// Runs once for each version of the map.
    pub fn follow(&mut self, map: &Map, types: &EntityTypes) {
        let shown = |mark: Mark| {
            let kind = mark.kind(map, types);
            let (mut color, mut toward) = (color(kind), None);
            let name = match mark.thing {
                Thing::Light(i) => {
                    let light = &map.lights[i];
                    color = color_of_light(light.color);
                    toward = light.cone.map(|cone| cone.direction);
                    toward.map_or("light", |_| "spotlight").into()
                }
                Thing::Sun => {
                    if let Some(sun) = map.sun {
                        color = color_of_light(sun.color);
                        toward = Some(sun.direction);
                    }
                    "sun".into()
                }
                Thing::Spawn(i) => {
                    let yaw = map.spawns[i].yaw;
                    toward = Some(Vec3::new(yaw.cos(), yaw.sin(), 0.0));
                    "player start".into()
                }
                Thing::Ladder(i) => {
                    if let VolumeKind::Ladder { facing } = map.volumes[i].kind {
                        toward = Some(facing);
                    }
                    "ladder".into()
                }
                Thing::Force(i) => match &map.volumes[i].kind {
                    VolumeKind::Force(known) => {
                        let (name, way) = force(known);
                        toward = way;
                        name.into()
                    }
                    _ => "force".into(),
                },
                Thing::Path(i) => format!("path {}", map.paths[i].name),
                Thing::Model(i) => missing(&map.models[i]),
                Thing::Entity(i) => title(&map.entities[i]),
            };
            Shown {
                mark,
                kind,
                color,
                toward,
                name,
                edges: mark.edges(map),
            }
        };
        self.all = editor_api::marks(map).into_iter().map(shown).collect();
        self.unseen = unseen_edges(map);
    }

    /// The furthest first.
    fn seen<'a>(&'a self, sight: &Sight) -> Vec<Seen<'a>> {
        let all = self.all.iter().filter(|_| !self.are_hidden);
        let all = all.filter(|shown| !self.hidden.contains(&shown.kind));
        let seen = all.filter_map(|shown| {
            let middle = shown.mark.middle();
            let distance = sight.distance(middle);
            let share = (NEAR / distance).min(1.0);
            let color = shown.color;
            let cut = |ends: &[Vec3; 2]| sight.cut(&Line { ends: *ends, color });
            let edges: Vec<_> = shown.edges.iter().filter_map(cut).collect();
            // Nothing of a path is in its middle.
            let at = sight.point(middle).filter(|_| shown.kind != Kind::Path);
            (at.is_some() || !edges.is_empty()).then(|| Seen {
                shown,
                color: shown.color.gamma_multiply(share.max(FAINT)),
                at,
                distance,
                size: (LARGE * share).max(SMALL),
                edges,
            })
        });
        let mut seen: Vec<_> = seen.collect();
        seen.sort_by(|a, b| b.distance.total_cmp(&a.distance));
        seen
    }

    pub fn shows_paths(&self) -> bool {
        !self.are_hidden && !self.hidden.contains(&Kind::Path)
    }

    /// `pointer` is where the mouse points at things, if it does.
    pub fn draw(
        &self,
        painter: &Painter,
        sight: &Sight,
        is_selected: impl Fn(&Mark) -> bool,
        pointer: Option<Pos2>,
    ) {
        if !self.are_hidden {
            for ends in &self.unseen {
                let color = UNSEEN.gamma_multiply(FAINT);
                if let Some(ends) = sight.cut(&Line { ends: *ends, color }) {
                    painter.line_segment(ends, Stroke::new(1.0, color));
                }
            }
        }
        let seen = self.seen(sight);
        for seen in &seen {
            let mark = &seen.shown.mark;
            let (color, width) = match is_selected(mark) {
                true => (SELECTED, LINE),
                false => (seen.color, 1.0),
            };
            if mark.has_size() {
                for corners in faces_toward(mark.bounds, sight) {
                    let face = sight.face(&corners);
                    let fill = color.gamma_multiply(INSIDE);
                    painter.add(Shape::convex_polygon(face, fill, Stroke::NONE));
                }
            }
            for edge in &seen.edges {
                painter.line_segment(*edge, Stroke::new(width, color));
            }
        }
        for seen in &seen {
            seen.draw(painter, sight, is_selected(&seen.shown.mark));
        }
        if let Some(pointer) = pointer
            && let Some(first) = under(&seen, pointer).first()
        {
            label(painter, pointer, &first.name);
        }
    }

    /// What a click selects: the closest mark, or else the outline of an area. If
    /// `is_selected` is there too, it is the one after that, so that clicking again
    /// reaches all of them.
    pub fn pick(
        &self,
        sight: &Sight,
        pointer: Pos2,
        is_selected: impl Fn(&Mark) -> bool,
    ) -> Option<&Mark> {
        let found = under(&self.seen(sight), pointer);
        let last = found.iter().position(|shown| is_selected(&shown.mark));
        let next = last.map_or(0, |i| (i + 1) % found.len());
        found.get(next).map(|shown| &shown.mark)
    }
}

impl VisibleMarks for Marks {
    fn shows(&self, mark: &Mark) -> bool {
        let mut all = self.all.iter();
        let known = all.find(|shown| shown.mark.thing == mark.thing);
        !self.are_hidden && known.is_some_and(|shown| !self.hidden.contains(&shown.kind))
    }
}

/// Every edge of the shapes that are never drawn, once.
fn unseen_edges(map: &Map) -> Vec<[Vec3; 2]> {
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    let mut edges = Vec::new();
    for brush in map
        .brushes
        .iter()
        .chain(moving)
        .filter(|brush| brush.unseen)
    {
        let first = edges.len();
        for face in brush.faces() {
            let corners = face.corners();
            for (i, &from) in corners.iter().enumerate() {
                let to = corners[(i + 1) % corners.len()];
                // The face on its other side has it the other way around.
                let is_known = |edge: &[Vec3; 2]| {
                    edge[0].distance_squared(to) < 1e-8 && edge[1].distance_squared(from) < 1e-8
                };
                if !edges[first..].iter().any(is_known) {
                    edges.push([from, to]);
                }
            }
        }
    }
    edges
}

/// Where a line of a map is in another version of it. None if it is gone.
pub fn follow_line(line: usize, old: &str, new: &str) -> Option<usize> {
    let [old, new] = [old, new].map(|text| text.lines().collect::<Vec<_>>());
    let i = line.checked_sub(1)?;
    let text = old.get(i)?;
    // Most changes are in one place, and everything around that is the same.
    let is_same = |(a, b): &(&&str, &&str)| a == b;
    let start = old.iter().zip(&new).take_while(is_same).count();
    if start > i {
        return Some(line);
    }
    let ends = old.iter().rev().zip(new.iter().rev());
    let end = ends.take_while(is_same).count();
    if end >= old.len() - i {
        return Some(line + new.len() - old.len());
    }
    // Only this line changed, even if another one still says the same.
    if old.len() == new.len() && start == i && end == old.len() - line {
        return Some(line);
    }
    let same = (1..=new.len()).filter(|other| new[other - 1] == *text);
    // Or someone changed it in its place.
    let in_place = (old.len() == new.len()).then_some(line);
    same.min_by_key(|other| other.abs_diff(line)).or(in_place)
}

/// The marks under the pointer from the closest one, and then areas by their outlines, and
/// paths.
fn under<'a>(seen: &[Seen<'a>], pointer: Pos2) -> Vec<&'a Shown> {
    let near = seen.iter().filter_map(|seen| {
        let off = seen.at?.distance(pointer);
        (off <= seen.size.max(REACH)).then_some((off, seen.shown))
    });
    let on_outline = seen.iter().filter_map(|seen| {
        let edges = seen.edges.iter();
        let off = edges.map(|edge| to_line(pointer, *edge)).reduce(f32::min)?;
        // After all marks.
        let is_mark = seen.at.is_some_and(|at| at.distance(pointer) <= seen.size);
        (off <= REACH && !is_mark).then_some((off + 1000.0, seen.shown))
    });
    let mut found: Vec<_> = near.chain(on_outline).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, shown)| shown).collect()
}

fn to_line(p: Pos2, [a, b]: [Pos2; 2]) -> f32 {
    let way = b - a;
    let along = (p - a).dot(way) / way.length_sq().max(1e-6);
    p.distance(a + way * along.clamp(0.0, 1.0))
}

impl Seen<'_> {
    fn draw(&self, painter: &Painter, sight: &Sight, is_selected: bool) {
        let Some(at) = self.at else {
            return;
        };
        let (size, color) = (self.size, self.color);
        if is_selected {
            painter.circle_stroke(at, size + 5.0, Stroke::new(LINE, SELECTED));
        }
        if size < DOT {
            painter.circle_filled(at, size, color);
            return;
        }
        painter.circle_filled(at, size + 2.0, SHADOW);
        let stroke = Stroke::new(2.0, color);
        // On the screen, for whatever has a direction.
        let way = self.shown.toward.and_then(|toward| {
            let middle = self.shown.mark.middle();
            let ends = [middle, middle + toward * self.distance * 0.1];
            let [from, to] = sight.cut(&Line { ends, color })?;
            Some(to - from)
        });
        let way = way.unwrap_or_default();
        let place = |x: f32, y: f32| at + vec2(x, y) * size;
        match self.shown.kind {
            Kind::Light => {
                painter.circle_filled(place(0.0, -0.2), size * 0.6, color);
                let base = Rect::from_center_size(place(0.0, 0.65), vec2(0.6, 0.4) * size);
                painter.rect_filled(base, 0.0, color);
            }
            Kind::Spotlight => {
                // Towards us or away from us, it shows its round side.
                let way = if way.length() < size {
                    painter.circle_stroke(at, size * 0.9, stroke);
                    vec2(0.0, 1.0)
                } else {
                    way.normalized()
                };
                let (start, end) = (at - way * size * 0.8, at + way * size * 0.8);
                let side = way.rot90() * size * 0.8;
                let cone = vec![start, end + side, end - side];
                painter.add(Shape::convex_polygon(cone, color, Stroke::NONE));
            }
            Kind::Sun => {
                painter.circle_filled(at, size * 0.5, color);
                for i in 0..8 {
                    let ray = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4) * size;
                    painter.line_segment([at + ray * 0.7, at + ray * 1.1], stroke);
                }
                arrow(painter, at, way, size, stroke);
            }
            Kind::PlayerStart => {
                painter.circle_filled(place(0.0, -0.5), size * 0.35, color);
                let body = [(-0.6, 0.8), (-0.35, 0.0), (0.35, 0.0), (0.6, 0.8)];
                let body = body.map(|(x, y)| place(x, y)).to_vec();
                painter.add(Shape::convex_polygon(body, color, Stroke::NONE));
                arrow(painter, at, way, size, stroke);
            }
            Kind::Sound => {
                let back = Rect::from_two_pos(place(-0.8, -0.3), place(-0.4, 0.3));
                painter.rect_filled(back, 0.0, color);
                let horn = [(-0.4, -0.3), (0.1, -0.75), (0.1, 0.75), (-0.4, 0.3)];
                let horn = horn.map(|(x, y)| place(x, y)).to_vec();
                painter.add(Shape::convex_polygon(horn, color, Stroke::NONE));
                for (x, y) in [(0.35, 0.35), (0.7, 0.7)] {
                    let wave = [(x - 0.1, -y), (x + 0.1, 0.0), (x - 0.1, y)];
                    let wave = wave.map(|(x, y)| place(x, y)).to_vec();
                    painter.add(Shape::line(wave, stroke));
                }
            }
            Kind::Area => {
                let square = Rect::from_center_size(at, Vec2::splat(size * 1.3));
                let corners = [
                    square.left_top(),
                    square.right_top(),
                    square.right_bottom(),
                    square.left_bottom(),
                    square.left_top(),
                ];
                painter.extend(Shape::dashed_line(&corners, stroke, 3.0, 2.0));
            }
            Kind::Ladder => {
                for x in [-0.45, 0.45] {
                    painter.line_segment([place(x, -0.8), place(x, 0.8)], stroke);
                }
                for y in [-0.5, 0.0, 0.5] {
                    painter.line_segment([place(-0.45, y), place(0.45, y)], stroke);
                }
                arrow(painter, at, way, size, stroke);
            }
            Kind::Force => {
                for (y, start, end) in [(-0.5, -0.8, 0.4), (0.0, -0.4, 0.8), (0.5, -0.8, 0.4)] {
                    painter.line_segment([place(start, y), place(end, y)], stroke);
                }
                arrow(painter, at, way, size, stroke);
            }
            Kind::Model => {
                let frame = Rect::from_center_size(at, Vec2::splat(size * 1.5));
                painter.rect_stroke(frame, 1.0, stroke, StrokeKind::Middle);
                painter.line_segment([frame.left_top(), frame.right_bottom()], stroke);
                painter.line_segment([frame.left_bottom(), frame.right_top()], stroke);
            }
            // Only its lines show it.
            Kind::Path => {}
            Kind::Entity => {
                let square = Rect::from_center_size(at, Vec2::splat(size));
                painter.rect_filled(square, 1.0, color);
            }
        }
    }
}

/// From the edge of a mark. Towards us or away from us, there is none.
fn arrow(painter: &Painter, at: Pos2, way: Vec2, size: f32, stroke: Stroke) {
    if way.length() > size {
        let way = way.normalized() * size;
        painter.arrow(at + way * 1.3, way * 1.5, stroke);
    }
}

/// Beside the pointer, and never outside of the view.
fn label(painter: &Painter, pointer: Pos2, text: &str) {
    let font = FontId::proportional(13.0);
    let text = painter.layout_no_wrap(text.into(), font, Color32::WHITE);
    let view = painter.clip_rect();
    let left = (pointer.x + 14.0).min(view.right() - text.size().x - 6.0);
    let place = Rect::from_min_size(pos2(left, pointer.y + 12.0), text.size());
    painter.rect_filled(place.expand(4.0), 3.0, Color32::from_black_alpha(200));
    painter.galley(place.min, text, Color32::WHITE);
}

/// The sides of a box that the camera sees from outside. So nothing covers the view
/// from inside.
fn faces_toward((min, max): (Vec3, Vec3), sight: &Sight) -> impl Iterator<Item = [Vec3; 4]> {
    let eye = sight.eye();
    let sides = (0..3).flat_map(move |axis| [(axis, min, false), (axis, max, true)]);
    let seen = sides.filter(move |(axis, side, is_high)| match is_high {
        true => eye[*axis] > side[*axis],
        false => eye[*axis] < side[*axis],
    });
    seen.map(move |(axis, side, _)| {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        [(min, min), (max, min), (max, max), (min, max)].map(|(a, b)| {
            let mut corner = side;
            (corner[u], corner[v]) = (a[u], b[v]);
            corner
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_force_is_called_what_it_does() {
        let named = |more: &str| {
            let text = format!("isotope-map 1\nspawn at 0 0 0\nforce min 0 0 0 max 1 1 1 {more}");
            let map = map_text::parse(text.as_bytes()).unwrap();
            let VolumeKind::Force(known) = &map.volumes[0].kind else {
                panic!("it is a force");
            };
            force(known)
        };
        assert_eq!(
            named("carry 1 0 0 push 0 9 0 throw 0 0 9"),
            ("jump pad", Some(Vec3::Z))
        );
        assert_eq!(named("carry 1 0 0 push 0 9 0"), ("wind", Some(Vec3::Y)));
        assert_eq!(named("carry -2 0 0"), ("conveyor", Some(Vec3::NEG_X)));
        assert_eq!(named("gravity 0.5"), ("gravity", None));
        assert_eq!(named(""), ("gravity", None));
    }

    #[test]
    fn a_line_is_found_again_in_another_version() {
        let old = "a\nlight 1\nb\nlight 1\nc";
        let find = |line, new| follow_line(line, old, new);
        assert_eq!(find(2, old), Some(2));
        assert_eq!(find(4, "new\na\nlight 1\nb\nlight 1\nc"), Some(5));
        assert_eq!(find(2, "a\nlight 2\nb\nlight 2\nc"), Some(2));
        assert_eq!(find(4, "light 1\nx\ny"), Some(1));
        // Its twin stays as it was.
        assert_eq!(find(2, "a\nlight 2\nb\nlight 1\nc"), Some(2));
        assert_eq!(find(2, "a\nb\nc"), None);
    }

    #[test]
    fn unseen_edges_lists_each_edge_of_unseen_shapes_once() {
        let parse = |body: &str| {
            let text = format!("isotope-map 1\nspawn at 0 0 0\n{body}");
            map_text::parse(text.as_bytes()).unwrap()
        };
        let drawn = parse("box min 0 0 0 max 1 1 1 texture tiles");
        assert!(unseen_edges(&drawn).is_empty());

        let with_unseen = parse(
            "box min 0 0 0 max 1 1 1 texture tiles\n\
             box min 2 0 0 max 3 1 1 texture tiles unseen\n\
             wedge min 4 0 0 max 5 1 1 rises +x texture tiles unseen\n\
             entity door name gate\n\
             box min 6 0 0 max 7 1 1 texture tiles entity gate unseen\n\
             box min 6 2 0 max 7 3 1 texture tiles entity gate",
        );
        // 12 edges for the unseen box, 9 for the unseen wedge, 12 for the unseen mover box.
        assert_eq!(unseen_edges(&with_unseen).len(), 12 + 9 + 12);

        let mut marks = Marks::default();
        marks.follow(&with_unseen, &EntityTypes::default());
        assert_eq!(marks.unseen.len(), 12 + 9 + 12);
        marks.follow(&drawn, &EntityTypes::default());
        assert!(marks.unseen.is_empty());
    }
}
