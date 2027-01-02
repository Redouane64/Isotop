// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sets::{MAX_WIDTH, Options, SETS, Set};
use editor_api::egui::{Color32, DragValue, Ui};
use editor_api::{
    Action, At, Icon, Key, Line, Mouse, Open, Request, Ribbon, Tool, choose_material, drop_down,
    path_lines,
};
use glam::Vec3;
use map_api::{MAX_COORDINATE, Map, NamedPath};
use paths::{Path, Point};
use serde_json::json;
use shape_tools::path::{new_path_name, path_text, why};
use shape_tools::{choose_grid, surface_under};

const COLOR: Color32 = Color32::from_rgb(255, 135, 50);
/// Of straight lines where no curve is possible.
const BROKEN: Color32 = Color32::from_rgb(255, 80, 70);
/// How far the crosses at points go, in metres.
const CROSS: f32 = 0.2;
/// How far beside a point a click still means it, in units of `Mouse::reach`.
const NEAR: f32 = 1.6;

/// Draws a path point after point, and lays rails and the like along one.
pub struct DrawPath {
    grid: f32,
    drawn: Option<Drawn>,
    /// Why the last click did nothing.
    refusal: Option<String>,
    /// The name of the path that was made or chosen last, which can be of another map.
    chosen: String,
    /// One of `SETS`, or the file of a group.
    set: String,
    options: Options,
}

impl Default for DrawPath {
    fn default() -> Self {
        Self {
            grid: 0.5,
            drawn: None,
            refusal: None,
            chosen: String::new(),
            set: SETS[0].0.into(),
            options: Options::default(),
        }
    }
}

/// A path that is not in the map yet.
struct Drawn {
    folder: String,
    map: String,
    points: Vec<Vec3>,
    /// Where a click would put the next one.
    next: Option<Next>,
}

#[derive(Clone, Copy, PartialEq)]
enum Next {
    Point(Vec3),
    /// The pointer is on the last point.
    Finish,
    /// It is on the first one.
    Close,
}

fn curve(points: &[Vec3], is_closed: bool) -> Result<Path, String> {
    let points: Vec<Point> = points
        .iter()
        .map(|place| Point {
            place: *place,
            radius: None,
        })
        .collect();
    Path::new(&points, is_closed).map_err(|error| why(&error))
}

/// Whether the pointer is on a place.
fn is_on(mouse: &Mouse, place: Vec3) -> bool {
    let off = match mouse.at {
        At::Flat { point, along } => with_axis(place - point, along, 0.0).length(),
        At::Ray { from, direction } => {
            let distance = (place - from).dot(direction);
            if distance <= 0.0 {
                return false;
            }
            place.distance(from + direction * distance) / distance
        }
    };
    off <= NEAR * mouse.reach
}

fn with_axis(mut p: Vec3, axis: usize, value: f32) -> Vec3 {
    p[axis] = value;
    p
}

impl DrawPath {
    /// The one that the tool draws now.
    fn drawn(&self, open: &Open) -> Option<&Drawn> {
        let drawn = self.drawn.as_ref();
        drawn.filter(|drawn| (&*drawn.folder, &*drawn.map) == (open.folder, open.map_name))
    }

    fn chosen<'a>(&self, open: &Open<'a>) -> Option<&'a NamedPath> {
        let paths = open.map.map_or(&[][..], |map| &map.paths);
        paths.iter().find(|path| path.name == self.chosen)
    }

    /// Where the pointer is: on the surface below it, or on the plane of a 2D view. What that
    /// doesn't show is as at the last point.
    fn place(&self, mouse: &Mouse, map: &Map, last: Option<Vec3>) -> Option<Vec3> {
        let start = map.spawns.first().map(|spawn| spawn.position);
        let last = last.or(start).unwrap_or_default();
        let (place, axis) = match mouse.at {
            At::Flat { point, along } => (with_axis(point, along, last[along]), along),
            At::Ray { from, direction } => surface_under(map, mouse).or_else(|| {
                let distance = (last.z - from.z) / direction.z;
                let place = (from + direction * distance).with_z(last.z);
                (distance > 0.0 && place.is_finite()).then_some((place, 2))
            })?,
        };
        let on_grid = (place / self.grid).round() * self.grid;
        let place = with_axis(on_grid, axis, place[axis]);
        (place.abs().max_element() <= MAX_COORDINATE).then_some(place)
    }

    fn next(&self, mouse: &Mouse, map: &Map, points: &[Vec3]) -> Option<Next> {
        // First those that can be seen.
        match points {
            [.., last] if is_on(mouse, *last) => return Some(Next::Finish),
            [first, _, _, ..] if is_on(mouse, *first) => return Some(Next::Close),
            _ => {}
        }
        let place = self.place(mouse, map, points.last().copied())?;
        Some(match points {
            [.., last] if *last == place => Next::Finish,
            [first, _, _, ..] if *first == place => Next::Close,
            _ => Next::Point(place),
        })
    }

    /// Puts the path in the map.
    fn finish(&mut self, is_closed: bool, open: &Open, requests: &mut Vec<Request>) {
        let (Some(map), Some(drawn)) = (open.map, self.drawn(open)) else {
            return;
        };
        if let Err(why) = curve(&drawn.points, is_closed) {
            self.refusal = Some(format!("This is no path yet: {why}."));
            return;
        }
        let name = new_path_name(map);
        let line = path_text(&name, &drawn.points, is_closed);
        requests.push(Request {
            command: "edit-map".into(),
            input: json!({
                "folder": open.folder,
                "map": open.map_name,
                "revision": open.revision,
                "edits": [{ "line": open.text.lines().count() + 1, "insert": [line] }],
            }),
        });
        self.chosen = name;
        self.drawn = None;
    }

    /// Takes back the last point. Returns whether there was one.
    fn take_back(&mut self, open: &Open) -> bool {
        self.refusal = None;
        if self.drawn(open).is_none() {
            return false;
        }
        if let Some(drawn) = &mut self.drawn {
            drawn.points.pop();
        }
        self.drawn.take_if(|drawn| drawn.points.is_empty());
        true
    }

    /// The row with the sets, for the chosen path.
    fn lay(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        let hint = "What to lay along the path. Save a path with what follows it as a group to \
                    have it here too.";
        drop_down(ui, short(&self.set).to_owned().as_str(), hint, |ui| {
            let own = SETS.iter().map(|(name, _)| *name);
            for name in own.chain(open.groups.iter().map(String::as_str)) {
                let hint = match name.ends_with(".group") {
                    true => "A group of the project. It needs one path, and what follows that.",
                    false => "A set that every project has",
                };
                let choice = ui.selectable_label(name == self.set, short(name));
                if choice.on_hover_text(hint).clicked() {
                    (self.set, self.options) = (name.into(), Options::default());
                    ui.close();
                }
            }
        });
        let known = SETS.iter().find(|(name, _)| *name == self.set);
        if let Some(set) = known.and_then(|(_, text)| Set::new(text).ok()) {
            let mut width = self.options.width.unwrap_or_else(|| set.width());
            let field = DragValue::new(&mut width)
                .range(0.1..=MAX_WIDTH)
                .speed(0.05)
                .max_decimals(2)
                .suffix(" m");
            let hint = "How wide all of it is. Drag it, or click it to write.";
            if ui.add(field).on_hover_text(hint).changed() {
                self.options.width = Some(width);
            }
            for name in set.materials() {
                let mut new = self.options.materials.get(&name).unwrap_or(&name).clone();
                if choose_material(ui, &name, open, &mut new) && !new.is_empty() {
                    self.options.materials.insert(name, new);
                }
            }
        }
        let hint = "Adds its lines to the map. They follow the path when it changes.";
        if ui.button("Lay").on_hover_text(hint).clicked() {
            let Options {
                width, materials, ..
            } = &self.options;
            let lay = json!({ "set": self.set, "width": width, "materials": materials });
            requests.push(Request {
                command: "change-things".into(),
                input: json!({
                    "folder": open.folder,
                    "map": open.map_name,
                    "steps": [{ "paths": [self.chosen], "lay": lay }],
                }),
            });
        }
    }
}

/// Of the file of a group, only the name.
fn short(set: &str) -> &str {
    let name = set.strip_prefix("groups/").unwrap_or(set);
    name.strip_suffix(".group").unwrap_or(name)
}

impl Tool for DrawPath {
    fn name(&self) -> &str {
        "Path"
    }

    fn icon(&self) -> Icon {
        Icon::Path
    }

    fn group(&self) -> &str {
        "Shapes"
    }

    fn hint(&self) -> &str {
        "Draws a path for rails, roads and trains. Click one point after another, and press \
         Enter. Then lay rails or a road along it in the row below."
    }

    fn next_step(&self, open: &Open) -> String {
        if let Some(refusal) = &self.refusal {
            return refusal.clone();
        }
        let Some(drawn) = self.drawn(open) else {
            return match self.chosen(open) {
                Some(path) => format!(
                    "The path {} is chosen. Lay something along it in the row above, change it \
                     with Select, or click where another path starts.",
                    path.name
                ),
                None => "Click where the path starts. In the 3D view, click on a surface.".into(),
            };
        };
        match drawn.next {
            Some(Next::Close) => "Click to close the path.".into(),
            Some(Next::Finish) if drawn.points.len() > 1 => "Click to finish the path here.".into(),
            _ if drawn.points.len() == 1 => {
                "Click where the path goes next. Escape takes the last point back.".into()
            }
            _ => "Click the next point. Enter or a double click finishes, a click on the first \
                  point closes the path, and Escape takes the last point back."
                .into(),
        }
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        let Some(map) = open.map else {
            return;
        };
        if self.drawn(open).is_none() {
            self.drawn = None;
        }
        let drawn = self.drawn.as_ref();
        let mut points = drawn.map_or(Vec::new(), |drawn| drawn.points.clone());
        let next = self.next(mouse, map, &points);
        if let Some(drawn) = &mut self.drawn {
            drawn.next = next;
        }
        if mouse.action != Action::Press {
            return;
        }
        self.refusal = None;
        let place = match next {
            Some(Next::Point(place)) => place,
            Some(Next::Close) => return self.finish(true, open, requests),
            // A double click where the first point goes is no path.
            Some(Next::Finish) if points.len() < 2 => return,
            Some(Next::Finish) => return self.finish(false, open, requests),
            None => {
                self.refusal = Some("Nothing is there. Click on a surface.".into());
                return;
            }
        };
        points.push(place);
        if points.len() > 1
            && let Err(why) = curve(&points, false)
        {
            self.refusal = Some(format!("The path can't go there: {why}."));
            return;
        }
        self.drawn = Some(Drawn {
            folder: open.folder.into(),
            map: open.map_name.into(),
            points,
            next: Some(Next::Finish),
        });
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let mut add = |ends, color| lines.push(Line { ends, color });
        let Some(drawn) = self.drawn(open) else {
            let chosen = self.chosen(open).into_iter();
            let chosen = chosen.flat_map(|named| path_lines(&named.path));
            return chosen.for_each(|ends| add(ends, COLOR));
        };
        let mut points = drawn.points.clone();
        if let Some(Next::Point(place)) = drawn.next {
            points.push(place);
        }
        for point in &points {
            for axis in Vec3::AXES {
                add([*point - axis * CROSS, *point + axis * CROSS], COLOR);
            }
        }
        match curve(&points, drawn.next == Some(Next::Close)) {
            Ok(path) => (path_lines(&path).into_iter()).for_each(|ends| add(ends, COLOR)),
            Err(_) => points
                .windows(2)
                .for_each(|ends| add([ends[0], ends[1]], BROKEN)),
        }
    }

    fn label(&self, open: &Open) -> Option<(Vec3, String)> {
        let drawn = self.drawn(open)?;
        let Some(Next::Point(place)) = drawn.next else {
            return None;
        };
        let way = place.distance(*drawn.points.last()?);
        Some((place, format!("{} m", (way * 100.0).round() / 100.0)))
    }

    fn options(&mut self, ribbon: &mut Ribbon, open: &Open, requests: &mut Vec<Request>) {
        ribbon.group("Grid", |ui| choose_grid(ui, &mut self.grid, "Snap to"));
        let Some(map) = open.map.filter(|map| !map.paths.is_empty()) else {
            return;
        };
        ribbon.group("Lay along path", |ui| {
            let name = self.chosen(open).map(|path| path.name.clone());
            let hint = "The path to lay something along";
            drop_down(ui, name.as_deref().unwrap_or("Choose a path"), hint, |ui| {
                for path in &map.paths {
                    let choice = ui.selectable_label(path.name == self.chosen, &path.name);
                    if choice.on_hover_text("Chooses this path").clicked() {
                        self.chosen = path.name.clone();
                        ui.close();
                    }
                }
            });
            if name.is_some() {
                self.lay(ui, open, requests);
            }
        });
    }

    fn delete(&mut self, open: &Open, _: &mut Vec<Request>) {
        self.take_back(open);
    }

    fn key(&mut self, key: Key, open: &Open, requests: &mut Vec<Request>) -> bool {
        match key {
            Key::Escape => self.take_back(open),
            Key::Enter | Key::NumpadEnter if self.drawn(open).is_some() => {
                self.finish(false, open, requests);
                true
            }
            _ => false,
        }
    }

    fn selected(&self, open: &Open) -> Option<usize> {
        self.chosen(open)?.line
    }

    fn select(&mut self, lines: &[usize], open: &Open) {
        let paths = open.map.map_or(&[][..], |map| &map.paths);
        let is_chosen = |path: &&NamedPath| path.line.is_some_and(|line| lines.contains(&line));
        let chosen = paths.iter().find(is_chosen);
        self.chosen = chosen.map_or(String::new(), |path| path.name.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "isotope-map 1\nspawn at 0 0 0.5\n\
        box min -50 -50 -1 max 50 50 0 texture a\npath path-1 at 0 0 9 at 5 0 9\n";

    fn with<T>(act: impl FnOnce(&Open) -> T) -> T {
        let map = map_text::parse(MAP.as_bytes()).unwrap();
        act(&Open {
            folder: "game",
            map_name: "maps/start.map",
            map: Some(&map),
            text: MAP,
            revision: "1",
            entity_types: &Default::default(),
            groups: &[],
            library: &(),
            files: &(),
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        })
    }

    fn click(tool: &mut DrawPath, open: &Open, at: At) -> Vec<Request> {
        let mut requests = Vec::new();
        for action in [Action::Move, Action::Press, Action::Release] {
            let mouse = Mouse {
                action,
                at,
                reach: 0.01,
                has_shift: false,
            };
            tool.mouse(&mouse, open, &mut requests);
        }
        requests
    }

    fn above(x: f32, y: f32) -> At {
        let point = Vec3::new(x, y, 0.0);
        At::Flat { point, along: 2 }
    }

    fn down(x: f32, y: f32) -> At {
        let from = Vec3::new(0.0, -20.0, 10.0);
        let direction = (Vec3::new(x, y, 0.0) - from).normalize();
        At::Ray { from, direction }
    }

    /// The new line, after the last one.
    fn line(requests: &[Request]) -> &str {
        let [request] = requests else {
            panic!("{} requests", requests.len());
        };
        assert_eq!(request.command, "edit-map");
        let edit = &request.input["edits"][0];
        assert_eq!(edit["line"], 5);
        edit["insert"][0].as_str().unwrap()
    }

    #[test]
    fn points_go_on_the_grid_and_enter_finishes() {
        with(|open| {
            let mut tool = DrawPath::default();
            // On the floor, and from above as high as the point before.
            assert!(click(&mut tool, open, down(0.1, 0.2)).is_empty());
            assert!(click(&mut tool, open, above(10.2, 0.1)).is_empty());
            assert!(click(&mut tool, open, above(10.0, 10.0)).is_empty());
            let mut requests = Vec::new();
            assert!(tool.key(Key::Enter, open, &mut requests));
            let expected = "path path-2  at 0 0 0  at 10 0 0  at 10 10 0";
            assert_eq!(line(&requests), expected);
            // It is not in the map yet, and nothing is left to finish.
            assert!(!tool.key(Key::Enter, open, &mut requests));
        });
    }

    #[test]
    fn a_double_click_finishes_and_one_on_the_first_point_closes() {
        with(|open| {
            let mut tool = DrawPath::default();
            click(&mut tool, open, above(0.0, 0.0));
            assert!(click(&mut tool, open, above(0.0, 0.0)).is_empty());
            click(&mut tool, open, above(9.0, 0.0));
            let requests = click(&mut tool, open, above(9.0, 0.0));
            assert_eq!(line(&requests), "path path-2  at 0 0 0.5  at 9 0 0.5");

            for (x, y) in [(0.0, 0.0), (9.0, 0.0), (9.0, 9.0)] {
                assert!(click(&mut tool, open, down(x, y)).is_empty());
            }
            let requests = click(&mut tool, open, down(0.0, 0.0));
            let expected = "path path-2  at 0 0 0  at 9 0 0  at 9 9 0  closed";
            assert_eq!(line(&requests), expected);
        });
    }

    #[test]
    fn escape_and_backspace_take_back_points_until_none_is_left() {
        with(|open| {
            let mut tool = DrawPath::default();
            for x in [0.0, 5.0, 9.0] {
                click(&mut tool, open, above(x, x * x));
            }
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            assert!(tool.key(Key::Escape, open, &mut requests));
            tool.key(Key::Enter, open, &mut requests);
            let step = tool.next_step(open);
            assert!(step.contains("at least 2 points"), "{step}");
            assert!(tool.key(Key::Escape, open, &mut requests));
            assert!(!tool.key(Key::Escape, open, &mut requests));
            assert!(requests.is_empty());
        });
    }

    #[test]
    fn a_point_that_turns_back_is_refused_and_the_others_stay() {
        with(|open| {
            let mut tool = DrawPath::default();
            for x in [0.0, 9.0, 4.0] {
                click(&mut tool, open, above(x, 0.0));
            }
            let step = tool.next_step(open);
            assert!(step.contains("turns back at point 2"), "{step}");
            let mut requests = Vec::new();
            tool.key(Key::Enter, open, &mut requests);
            assert_eq!(line(&requests), "path path-2  at 0 0 0.5  at 9 0 0.5");
        });
    }
}
