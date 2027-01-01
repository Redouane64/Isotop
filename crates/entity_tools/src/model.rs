// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::place::{COLOR, CROSS, Here, Spot, end, find, numbers};
use editor_api::egui::{DragValue, Ui};
use editor_api::{
    Action, ChosenModel, Dragged, Icon, Line, Mouse, Open, Request, Ribbon, RibbonButton, Tool,
    choose_model, drop_down, rows,
};
use glam::{Mat3, Vec3};
use map_api::{MAX_SCALE, MIN_SCALE, Map, Solid};
use serde_json::json;

/// How far the buttons can turn it, in degrees.
const STEPS: [f64; 3] = [15.0, 45.0, 90.0];

/// Puts a model where people click.
pub struct ModelTool {
    chosen: ChosenModel,
    /// In degrees to the left, seen from above.
    turn: f64,
    step: f64,
    scale: f64,
    solid: Solid,
    here: Option<Here>,
}

/// The eight corners of the box around a model, turned and in its size, seen from its
/// origin. Each bit of an index says on which side of an axis a corner is.
type Corners = [Vec3; 8];

impl ModelTool {
    pub fn new(chosen: ChosenModel) -> Self {
        Self {
            chosen,
            turn: 0.0,
            step: 45.0,
            scale: 1.0,
            solid: Solid::default(),
            here: None,
        }
    }

    /// Why a click can't place anything now.
    fn obstacle(&self, open: &Open) -> Option<String> {
        let name = self.chosen.get();
        let models = open.library.models();
        if name.is_empty() {
            let why = match models {
                Some([]) => {
                    "The project has no models. Save a .blend or .glb file in its folder models."
                }
                _ => "Choose a model in the ribbon.",
            };
            return Some(why.into());
        }
        let is_there = match models {
            Some(all) => all.iter().any(|model| model.name == name),
            // Until the list is there, unless it can't be read.
            None => open.library.models_problem().is_none(),
        };
        // Its file may come later, as that of a texture may.
        if !is_there {
            return None;
        }
        if let Some(details) = open.library.model_details(&name) {
            let problem = details.problem.as_ref()?;
            return Some(format!("{name} can't be shown: {problem}"));
        }
        let is_read = size(open, &name).is_some();
        (!is_read).then(|| format!("Reading {name}. Wait a moment."))
    }

    /// None while nobody knows how large it is, such as if its file is missing.
    fn corners(&self, open: &Open) -> Option<Corners> {
        let (min, max) = size(open, &self.chosen.get())?;
        let turned = Mat3::from_rotation_z(self.turn.to_radians() as f32) * self.scale as f32;
        let side = |i: usize, axis: usize| if i >> axis & 1 == 1 { max } else { min }[axis];
        let corner = |i| turned * Vec3::from([0, 1, 2].map(|axis| side(i, axis)));
        Some(std::array::from_fn(corner))
    }

    /// Leaves out what is as it would be without.
    fn line(&self, at: Vec3) -> String {
        let mut line = format!("model {}  at {}", self.chosen.get(), numbers(at));
        let (turn, scale) = (rounded(self.turn), rounded(self.scale));
        if turn != 0.0 {
            line += &format!("  turn {turn}");
        }
        if scale != 1.0 {
            line += &format!("  scale {scale}");
        }
        if self.solid != Solid::default() {
            line += &format!("  solid {}", self.solid.name());
        }
        line
    }

    fn choose_turn(&mut self, ui: &mut Ui) {
        for (icon, side, way) in [(Icon::Reset, "Left", 1.0), (Icon::TurnRight, "Right", -1.0)] {
            let name = format!("{side} {}°", self.step);
            let button = ui.add(RibbonButton::new(icon, &name));
            let hint = "Turns the next model, seen from above. Choose how far with Turn by.";
            if button.on_hover_text(hint).clicked() {
                self.turn = (self.turn + way * self.step).rem_euclid(360.0);
            }
        }
        rows(ui, |ui| {
            let field = DragValue::new(&mut self.turn)
                .range(-360.0..=360.0)
                .max_decimals(3)
                .prefix("Turned to ")
                .suffix("°");
            ui.add(field).on_hover_text(
                "How far it is turned to the left, seen from above. Drag it, or click it to \
                 write.",
            );
            let hint = "How far the two buttons turn it";
            drop_down(ui, &format!("Turn by {}°", self.step), hint, |ui| {
                for step in STEPS {
                    let choice = ui.selectable_value(&mut self.step, step, format!("{step}°"));
                    if choice.on_hover_text(hint).clicked() {
                        ui.close();
                    }
                }
            });
        });
    }
}

impl Tool for ModelTool {
    fn name(&self) -> &str {
        "Model"
    }

    fn icon(&self) -> Icon {
        Icon::Package
    }

    fn group(&self) -> &str {
        "Entities"
    }

    fn hint(&self) -> &str {
        "Adds models, such as chairs from Blender. Choose one beside the tools, and click \
         where it stands."
    }

    fn next_step(&self, open: &Open) -> String {
        if let Some(why) = self.obstacle(open) {
            return why;
        }
        let name = self.chosen.get();
        let here = self.here.as_ref().filter(|here| here.is_in(open));
        match here.is_some_and(|here| here.pointer.is_none()) {
            true => format!("No surface is under the pointer. Point at one to place {name}."),
            false => format!(
                "Click on a floor, a wall or a model to place {name}, or let go of it there. \
                 In a 2D view, anywhere will do."
            ),
        }
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        let Some(map) = open.map else {
            return;
        };
        if !self.here.as_ref().is_some_and(|here| here.is_in(open)) {
            self.here = Some(Here::new(open, map));
        }
        let can_place = mouse.action == Action::Press && self.obstacle(open).is_none();
        let corners = self.corners(open);
        let Some(here) = &mut self.here else {
            return;
        };
        here.pointer = find(&mouse.at, map, here.last);
        let Some(spot) = here.pointer.filter(|_| can_place) else {
            return;
        };
        let at = origin(&spot, corners.as_ref());
        // Where it stands, which is not inside of the wall that someone clicked.
        let lowest = corners.iter().flatten().map(|corner| corner.z);
        here.last = at + Vec3::Z * lowest.reduce(f32::min).unwrap_or(0.0);
        requests.push(insert(open, map, self.line(at)));
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let here = self.here.as_ref().filter(|here| here.is_in(open));
        let Some(spot) = here.and_then(|here| here.pointer) else {
            return;
        };
        if self.obstacle(open).is_some() {
            return;
        }
        let mut add = |a, b| {
            let (ends, color) = ([a, b], COLOR);
            lines.push(Line { ends, color });
        };
        let Some(corners) = self.corners(open) else {
            for axis in Vec3::AXES {
                add(spot.at - axis * CROSS, spot.at + axis * CROSS);
            }
            return;
        };
        let at = origin(&spot, Some(&corners));
        let corners = corners.map(|corner| at + corner);
        for axis in [1, 2, 4] {
            for i in (0..8).filter(|i| i & axis == 0) {
                add(corners[i], corners[i | axis]);
            }
        }
        // From the middle of the ground to the front, which is -Y, so that people see how
        // it is turned.
        let front = (corners[0] + corners[1]) / 2.0;
        add((corners[0] + corners[3]) / 2.0, front);
    }

    fn takes(&mut self, dragged: &Dragged, open: &Open) -> bool {
        let Dragged::Model(name) = dragged;
        // Its size comes with that, and the ribbon with the choice is not there to ask for it.
        open.library.model_picture(name);
        self.chosen.set(name);
        true
    }

    fn options(&mut self, ribbon: &mut Ribbon, open: &Open, _: &mut Vec<Request>) {
        ribbon.group("What to place", |ui| {
            let mut name = self.chosen.get();
            if choose_model(ui, "model", open, &mut name) {
                self.chosen.set(&name);
            }
        });
        ribbon.group("Turn", |ui| self.choose_turn(ui));
        ribbon.group("Size", |ui| {
            let scale = DragValue::new(&mut self.scale)
                .range(f64::from(MIN_SCALE)..=f64::from(MAX_SCALE))
                .speed(0.01)
                .max_decimals(3)
                .prefix("Scale ");
            ui.add(scale)
                .on_hover_text("How large it is. 1 is as large as in its file.");
        });
        ribbon.group("What players bump into", |ui| {
            let text = format!("Solid: {}", self.solid.name());
            let hint = "What players bump into. Click to choose something else.";
            drop_down(ui, &text, hint, |ui| {
                for (solid, hint) in Solid::ALL.map(|solid| (solid, about(solid))) {
                    let choice = ui.selectable_value(&mut self.solid, solid, solid.name());
                    if choice.on_hover_text(hint).clicked() {
                        ui.close();
                    }
                }
            });
        });
    }
}

fn about(solid: Solid) -> &'static str {
    match solid {
        Solid::Hull => "A close shape around the model, without hollows",
        Solid::Box => "The box around the model",
        Solid::None => "Players and shots go through it",
    }
}

/// The box around a model, seen from its origin. The map knows it too if it has one.
fn size(open: &Open, name: &str) -> Option<(Vec3, Vec3)> {
    if let Some(details) = open.library.model_details(name) {
        let is_known = details.problem.is_none();
        return is_known.then(|| (details.min.into(), details.max.into()));
    }
    let mut same = open.map?.models.iter().filter(|model| model.name == name);
    let shape = same.find_map(|model| model.shape.as_ref())?;
    Some((shape.min, shape.max))
}

/// Where the origin goes so that the box touches the surface from outside.
fn origin(spot: &Spot, corners: Option<&Corners>) -> Vec3 {
    // On a slope, the lowest point stands where people point. It would hover if none of
    // the box could be in the ground.
    let normal = match spot.out.z == 0.0 {
        true => spot.normal,
        false => spot.out,
    };
    let depths = corners.into_iter().flatten().map(|c| -normal.dot(*c));
    let depth = depths.reduce(f32::max).unwrap_or(0.0);
    spot.at + spot.out * (depth / normal.dot(spot.out))
}

fn insert(open: &Open, map: &Map, line: String) -> Request {
    Request {
        command: "edit-map".into(),
        input: json!({
            "folder": open.folder, "map": open.map_name, "revision": open.revision,
            "edits": [{ "line": end(map), "insert": [line] }],
        }),
    }
}

/// As exact as places are, without -0.
fn rounded(n: f64) -> f64 {
    (n * 1000.0).round() / 1000.0 + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_api::egui::load::SizedTexture;
    use editor_api::{At, Library, MapMaterial, MapModel, ModelDetails};
    use map_api::{ModelShape, Reach};
    use std::sync::Arc;
    use world::EntityTypes;

    const MAP: &str = "isotope-map 1\nspawn at 1 1 0\n\
        box min 0 0 -1 max 8 8 0 texture a\nbox min 0 8 0 max 8 9 4 texture a\n\
        box min 0 0 4 max 8 8 5 texture a\nmodel crate at 6 6 0\n";
    /// Its origin is not in the middle, and above its lowest point.
    const MIN: Vec3 = Vec3::new(-0.5, -0.25, -0.125);
    const MAX: Vec3 = Vec3::new(0.5, 0.75, 1.0);

    struct Models(Vec<MapModel>, ModelDetails);

    impl Models {
        fn new(names: &[&str]) -> Self {
            let model = |name: &&str| MapModel {
                name: (*name).into(),
                file: format!("models/{name}.glb"),
                package: None,
            };
            let details = ModelDetails {
                min: MIN.into(),
                max: MAX.into(),
                ..ModelDetails::default()
            };
            Self(names.iter().map(model).collect(), details)
        }
    }

    impl Library for Models {
        fn materials(&self) -> Option<&[MapMaterial]> {
            None
        }
        fn problem(&self) -> Option<&str> {
            None
        }
        fn picture(&self, _: &str) -> Option<SizedTexture> {
            None
        }
        fn models(&self) -> Option<&[MapModel]> {
            Some(&self.0)
        }
        fn model_details(&self, model: &str) -> Option<&ModelDetails> {
            (model != "new").then_some(&self.1)
        }
    }

    /// As the editor reads it.
    fn read(text: &str) -> Map {
        let mut map = map_text::parse(text.as_bytes()).unwrap();
        for model in &mut map.models {
            model.shape = Some(Arc::new(ModelShape {
                min: MIN,
                max: MAX,
                opaque: Vec::new(),
            }));
            let corner = |i: usize| {
                let side = |axis: usize| if i >> axis & 1 == 1 { MAX } else { MIN }[axis];
                Vec3::from([0, 1, 2].map(side))
            };
            let reach = Reach::of((0..8).map(corner)).unwrap();
            model.brushes = reach.place(model).into_iter().collect();
        }
        map
    }

    fn with_open<T>(map: &Map, library: &dyn Library, act: impl FnOnce(&Open) -> T) -> T {
        act(&Open {
            folder: "game",
            map_name: "maps/start.map",
            map: Some(map),
            text: "",
            revision: "1",
            entity_types: &EntityTypes::default(),
            groups: &[],
            library,
            files: &(),
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        })
    }

    fn tool(name: &str) -> ModelTool {
        let chosen = ChosenModel::default();
        chosen.set(name);
        ModelTool::new(chosen)
    }

    fn mouse(action: Action, at: At) -> Mouse {
        Mouse {
            action,
            at,
            reach: 0.1,
            has_shift: false,
        }
    }

    fn ray(from: [f32; 3], direction: [f32; 3]) -> At {
        At::Ray {
            from: from.into(),
            direction: Vec3::from(direction).normalize(),
        }
    }

    fn flat(point: [f32; 3], along: usize) -> At {
        let point = point.into();
        At::Flat { point, along }
    }

    /// The line that a click adds. The map has to understand it.
    fn click_in(text: &str, tool: &mut ModelTool, at: At) -> Option<String> {
        let map = read(text);
        with_open(&map, &Models::new(&["crate"]), |open| {
            let mut requests = Vec::new();
            tool.mouse(&mouse(Action::Move, at), open, &mut requests);
            assert!(requests.is_empty());
            tool.mouse(&mouse(Action::Press, at), open, &mut requests);
            tool.mouse(&mouse(Action::Release, at), open, &mut requests);
            assert!(requests.len() <= 1);
            let request = requests.pop()?;
            assert_eq!(request.command, "edit-map");
            let edit = &request.input["edits"][0];
            assert_eq!(edit["line"], text.lines().count() + 1);
            let line = edit["insert"][0].as_str().unwrap().to_owned();
            read(&format!("{text}{line}\n"));
            Some(line)
        })
    }

    fn click(tool: &mut ModelTool, at: At) -> String {
        click_in(MAP, tool, at).unwrap()
    }

    const DOWN: [f32; 3] = [0.0, 0.0, -1.0];

    #[test]
    fn a_model_touches_the_surface_and_is_never_inside_of_it() {
        let mut tool = tool("crate");
        let floor = ray([2.1, 2.9, 3.0], DOWN);
        assert_eq!(click(&mut tool, floor), "model crate  at 2 3 0.125");
        let ceiling = ray([2.1, 2.9, 3.0], [0.0, 0.0, 1.0]);
        assert_eq!(click(&mut tool, ceiling), "model crate  at 2 3 3");
        let wall = ray([2.1, 4.0, 1.1], [0.0, 1.0, 0.0]);
        assert_eq!(click(&mut tool, wall), "model crate  at 2 7.25 1");
        // Now its back is at the wall, and that is closer to its origin.
        tool.turn = 180.0;
        assert_eq!(click(&mut tool, wall), "model crate  at 2 7.75 1  turn 180");
    }

    #[test]
    fn a_model_stands_on_another_one_and_against_it() {
        let mut tool = tool("crate");
        let above = ray([6.1, 6.1, 3.0], DOWN);
        assert_eq!(click(&mut tool, above), "model crate  at 6 6 1.125");
        // Its front is at y = 5.75.
        let front = ray([6.1, 3.0, 0.6], [0.0, 1.0, 0.0]);
        assert_eq!(click(&mut tool, front), "model crate  at 6 5 0.5");
        // People see one that players walk through just as well.
        let text = MAP.replace("at 6 6 0", "at 6 6 0 scale 2 solid none");
        let line = click_in(&text, &mut tool, above).unwrap();
        assert_eq!(line, "model crate  at 6 6 2.125");
    }

    #[test]
    fn a_model_beside_a_slanted_wall_only_touches_it() {
        let text = format!("{MAP}box min 1 3 0 max 5 4 3 texture a turn 30\n");
        let mut tool = tool("crate");
        let line = click_in(&text, &mut tool, ray([3.0, 0.5, 1.0], [0.0, 1.0, 0.0])).unwrap();
        let map = read(&format!("{text}{line}\n"));
        let (wall, model) = (map.brushes.last().unwrap(), map.models.last().unwrap());
        let corners = tool_corners(&tool, &map);
        let outside = |face: &map_api::Face| {
            let far = corners.map(|c| face.plane.normal.dot(model.position + c));
            far.into_iter().fold(f32::MAX, f32::min) - face.plane.distance
        };
        let distance = wall.faces().iter().map(outside).fold(f32::MIN, f32::max);
        assert!(distance.abs() < 0.002, "{line} is {distance} away");
    }

    fn tool_corners(tool: &ModelTool, map: &Map) -> Corners {
        let models = Models::new(&["crate"]);
        with_open(map, &models, |open| tool.corners(open).unwrap())
    }

    #[test]
    fn the_line_has_only_what_is_chosen() {
        let mut tool = tool("crate");
        (tool.turn, tool.scale) = (22.5, 2.0);
        tool.solid = Solid::Box;
        let line = click(&mut tool, ray([2.1, 2.9, 3.0], DOWN));
        let expected = "model crate  at 2 3 0.25  turn 22.5  scale 2  solid box";
        assert_eq!(line, expected);
    }

    #[test]
    fn a_2d_view_puts_it_where_the_last_one_stands() {
        let mut tool = tool("crate");
        let above = flat([3.1, 2.9, 0.0], 2);
        // At first, that is the first player start.
        assert_eq!(click(&mut tool, above), "model crate  at 3 3 0.125");
        let front = flat([4.1, 0.0, 2.1], 1);
        assert_eq!(click(&mut tool, front), "model crate  at 4 3 2.125");
        // Not inside of the wall.
        click(&mut tool, ray([2.1, 4.0, 1.1], [0.0, 1.0, 0.0]));
        assert_eq!(click(&mut tool, front), "model crate  at 4 7.25 2.125");
        assert_eq!(click(&mut tool, above), "model crate  at 3 3 2.125");
    }

    #[test]
    fn the_box_shows_where_a_click_puts_it() {
        let mut tool = tool("crate");
        (tool.turn, tool.scale) = (90.0, 2.0);
        let map = read(MAP);
        let lines = with_open(&map, &Models::new(&["crate"]), |open| {
            let at = mouse(Action::Move, ray([2.1, 2.9, 3.0], DOWN));
            tool.mouse(&at, open, &mut Vec::new());
            let mut lines = Vec::new();
            tool.draw(open, &mut lines);
            lines
        });
        // The edges of the box, and the way to its front.
        assert_eq!(lines.len(), 13);
        let ends = || lines.iter().flat_map(|line| line.ends);
        let min = ends().reduce(Vec3::min).unwrap();
        let max = ends().reduce(Vec3::max).unwrap();
        assert!(min.distance(Vec3::new(0.5, 2.0, 0.0)) < 1e-5, "{min}");
        assert!(max.distance(Vec3::new(2.5, 4.0, 2.25)) < 1e-5, "{max}");
        // What was -Y is now +X.
        let [_, front] = lines[12].ends;
        assert!(front.distance(Vec3::new(2.5, 3.0, 0.0)) < 1e-5, "{front}");
    }

    #[test]
    fn a_model_that_belongs_to_an_entity_carries_others_too() {
        let map = format!("{MAP}entity door name gate\nmodel crate at 3 3 0.125 entity gate\n");
        let at = ray([3.1, 3.1, 3.0], DOWN);
        let line = click_in(&map, &mut tool("crate"), at).unwrap();
        assert_eq!(line, "model crate  at 3 3 1.25");
    }

    #[test]
    fn what_can_not_be_placed_says_why() {
        let map = read(MAP);
        let says = |name: &str, library: &dyn Library| {
            with_open(&map, library, |open| {
                let mut tool = tool(name);
                let mut requests = Vec::new();
                let at = mouse(Action::Press, ray([2.1, 2.9, 3.0], DOWN));
                tool.mouse(&at, open, &mut requests);
                (tool.next_step(open), requests.len())
            })
        };
        let models = Models::new(&["crate", "new", "broken"]);
        let (text, count) = says("", &models);
        assert!(text.starts_with("Choose a model"), "{text}");
        assert_eq!(count, 0);
        let (text, count) = says("", &Models::new(&[]));
        assert!(text.contains(".blend") && text.contains(".glb"), "{text}");
        assert_eq!(count, 0);
        let expected = ("Reading new. Wait a moment.".to_owned(), 0);
        assert_eq!(says("new", &models), expected);
        let mut broken = models;
        broken.1.problem = Some("it is no model".into());
        let expected = ("broken can't be shown: it is no model".to_owned(), 0);
        assert_eq!(says("broken", &broken), expected);
        // It may come later, as a texture may.
        assert_eq!(says("missing", &broken).1, 1);
        // The map knows how large it is, even if the library doesn't yet.
        assert_eq!(says("crate", &()).1, 1);
    }

    #[test]
    fn nothing_is_placed_in_the_sky() {
        let mut tool = tool("crate");
        let sky = ray([9.0, -9.0, 3.0], DOWN);
        assert_eq!(click_in(MAP, &mut tool, sky), None);
        let map = read(MAP);
        let text = with_open(&map, &(), |open| tool.next_step(open));
        assert!(text.starts_with("No surface is under"), "{text}");
    }
}
