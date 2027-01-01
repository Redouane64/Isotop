// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use editor_api::egui::containers::menu::{MenuButton, MenuConfig};
use editor_api::egui::{Color32, PopupCloseBehavior, ScrollArea, TextEdit, Ui};
use editor_api::{Action, At, Icon, Line, Mouse, Open, Request, Tool, new_name};
use glam::Vec3;
use map_api::{Brush, MAX_COORDINATE, Map, PlacedModel, Reach, Solid};
use serde_json::json;
use world::{EntityType, Value};

/// Everything is placed at multiples of this, in metres.
const GRID: f32 = 0.25;
/// Size of a new area, such as that of a trigger.
const AREA: f32 = 1.0;
/// How far a light is from the surface that was clicked. Inside of it, it would
/// light up nothing.
const OFF_SURFACE: f32 = 0.25;
/// How high a light hangs if it is placed from above.
const OFF_GROUND: f32 = 2.0;
/// From the middle of the cross to its ends.
pub const CROSS: f32 = 0.3;
pub const COLOR: Color32 = Color32::WHITE;

/// What people can place.
#[derive(Clone, Debug, Default, PartialEq)]
enum What {
    #[default]
    Light,
    Spawn,
    /// The name of its type.
    Entity(String),
    /// The file of a group.
    Group(String),
}

impl What {
    fn name(&self) -> &str {
        match self {
            Self::Light => "light",
            Self::Spawn => "player start",
            Self::Entity(name) => name,
            Self::Group(file) => {
                let name = file.strip_prefix("groups/").unwrap_or(file);
                name.strip_suffix(".group").unwrap_or(name)
            }
        }
    }
}

/// Puts something new where people click.
#[derive(Default)]
pub struct Place {
    chosen: What,
    /// What people write to find it.
    search: String,
    here: Option<Here>,
}

/// What it remembers of a map.
pub struct Here {
    folder: String,
    map: String,
    /// The last place. A 2D view does not show one of its coordinates, so what is
    /// placed there gets that from here.
    pub last: Vec3,
    /// Where the pointer is. In the 3D view, there may be nothing below it.
    pub pointer: Option<Spot>,
}

/// Where something new goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: Vec3,
    /// The way out of the surface there, along the axis that is closest to it.
    pub out: Vec3,
    /// The same, exactly.
    pub normal: Vec3,
    seen: Seen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    OnSurface,
    FromAbove,
    FromSide,
}

impl Tool for Place {
    fn name(&self) -> &str {
        "Place"
    }

    fn icon(&self) -> Icon {
        Icon::PinPlus
    }

    fn group(&self) -> &str {
        "Entities"
    }

    fn hint(&self) -> &str {
        "Adds lights, player starts, entities and saved groups. Choose what in the row \
         below, and click where it goes."
    }

    fn next_step(&self, open: &Open) -> String {
        let name = self.chosen.name();
        if let What::Entity(name) = &self.chosen
            && let Some(known) = open.entity_types.get(name)
            && !has_area(known)
            && origin(known).is_none()
        {
            return format!("Click anywhere to add this: {name}. It has no place in the map.");
        }
        let here = self.here.as_ref().filter(|here| here.is_in(open));
        match here.is_some_and(|here| here.pointer.is_none()) {
            true => format!("No surface is under the pointer. Click on one to place this: {name}."),
            false => {
                format!("Click on a surface to place this: {name}. In a 2D view, click anywhere.")
            }
        }
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        let Some(map) = open.map else {
            return;
        };
        if !self.here.as_ref().is_some_and(|here| here.is_in(open)) {
            self.here = Some(Here::new(open, map));
        }
        let Some(here) = &mut self.here else {
            return;
        };
        here.pointer = find(&mouse.at, map, here.last);
        let Some(spot) = here.pointer.filter(|_| mouse.action == Action::Press) else {
            return;
        };
        // From the side, a light is not where the ground is.
        if self.chosen != What::Light || spot.seen == Seen::OnSurface {
            here.last = spot.at;
        }
        let mut input = json!({
            "folder": open.folder, "map": open.map_name, "revision": open.revision,
        });
        let line = match &self.chosen {
            What::Light => light_line(&spot),
            What::Spawn => format!("spawn at {}  facing 0", numbers(spot.at)),
            What::Entity(name) => entity_line(name, &spot, open, map),
            What::Group(file) => {
                input["group"] = json!(file);
                input["at"] = json!(spot.at.to_array());
                let command = "place-group".into();
                return requests.push(Request { command, input });
            }
        };
        input["edits"] = json!([{ "line": end(map), "insert": [line] }]);
        let command = "edit-map".into();
        requests.push(Request { command, input });
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let here = self.here.as_ref().filter(|here| here.is_in(open));
        let Some(spot) = here.and_then(|here| here.pointer) else {
            return;
        };
        let mut add = |a, b| {
            let (ends, color) = ([a, b], COLOR);
            lines.push(Line { ends, color });
        };
        if let What::Entity(name) = &self.chosen
            && open.entity_types.get(name).is_some_and(has_area)
        {
            let (min, max) = area(&spot);
            let size = max - min;
            for (along, a, b) in [(0, 1, 2), (1, 0, 2), (2, 0, 1)] {
                let [along, a, b] = [along, a, b].map(|axis| Vec3::AXES[axis] * size[axis]);
                for corner in [Vec3::ZERO, a, b, a + b] {
                    add(min + corner, min + corner + along);
                }
            }
            return;
        }
        let middle = match self.chosen {
            What::Light => light(&spot),
            _ => spot.at,
        };
        for axis in Vec3::AXES {
            add(middle - axis * CROSS, middle + axis * CROSS);
        }
    }

    fn options(&mut self, ui: &mut Ui, open: &Open, _: &mut Vec<Request>) {
        // Otherwise it would close when people click where they want to write.
        let stays = PopupCloseBehavior::CloseOnClickOutside;
        let menu = MenuButton::new(self.chosen.name());
        let menu = menu.config(MenuConfig::new().close_behavior(stays));
        let (button, _) = menu.ui(ui, |ui| {
            let search = TextEdit::singleline(&mut self.search).hint_text("Search");
            ui.add(search)
                .on_hover_text("Write a part of the name or the description to find it");
            let list = ScrollArea::vertical().max_height(300.0);
            list.show(ui, |ui| {
                for (what, description) in choices(open, &self.search) {
                    let button = ui.selectable_label(what == self.chosen, what.name());
                    if button.on_hover_text(description).clicked() {
                        self.chosen = what;
                        ui.close();
                    }
                }
            });
        });
        button.on_hover_text("What a click places. Click here to choose something else.");
    }
}

impl Here {
    pub fn new(open: &Open, map: &Map) -> Self {
        Self {
            folder: open.folder.into(),
            map: open.map_name.into(),
            last: map.spawns.first().map_or(Vec3::ZERO, |s| s.position),
            pointer: None,
        }
    }

    pub fn is_in(&self, open: &Open) -> bool {
        self.folder == open.folder && self.map == open.map_name
    }
}

/// What the list offers, each with its description. A type that needs shapes does
/// nothing without them, so it is not there.
fn choices(open: &Open, search: &str) -> Vec<(What, String)> {
    let own = [
        (What::Light, "A lamp that shines in all directions"),
        (What::Spawn, "A place where players appear"),
    ];
    let own = own.map(|(what, text)| (what, text.to_owned()));
    let types = open.entity_types.iter();
    let types = types.filter(|t| !t.does_need_shapes()).map(|t| {
        let mut text = t.description().to_owned();
        if !has_area(t) && origin(t).is_none() {
            text += ". It has no place, so it does not matter where you click";
        }
        (What::Entity(t.name().into()), text)
    });
    let groups = open.groups.iter();
    let groups = groups.map(|file| (What::Group(file.clone()), "A saved group".to_owned()));
    let search = search.trim().to_lowercase();
    let is_found = |text: &str| text.to_lowercase().contains(&search);
    let all = own.into_iter().chain(types).chain(groups);
    all.filter(|(what, text)| is_found(what.name()) || is_found(text))
        .collect()
}

fn has_vector(entity_type: &EntityType, name: &str) -> bool {
    let mut properties = entity_type.properties().iter();
    properties.any(|p| p.name == name && matches!(p.default, Value::Vector(_)))
}

/// The property that says where such an entity is, as `editor_api::place` reads it.
fn origin(entity_type: &EntityType) -> Option<&'static str> {
    let mut names = ["origin", "at"].into_iter();
    names.find(|name| has_vector(entity_type, name))
}

fn has_area(entity_type: &EntityType) -> bool {
    origin(entity_type).is_none()
        && has_vector(entity_type, "min")
        && has_vector(entity_type, "max")
}

/// `last` has the coordinate that a 2D view does not show.
pub fn find(at: &At, map: &Map, last: Vec3) -> Option<Spot> {
    match *at {
        At::Ray { from, direction } => {
            let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
            let boxes: Vec<_> = map.models.iter().filter_map(around).collect();
            let models = map
                .models
                .iter()
                .flat_map(|model| &model.brushes)
                .chain(&boxes);
            let all = map.brushes.iter().chain(moving).chain(models);
            surface(all, from, direction)
        }
        At::Flat { point, along } => {
            let mut at = snap(point);
            at[along] = last[along];
            Some(Spot {
                at,
                out: Vec3::Z,
                normal: Vec3::Z,
                seen: match along {
                    2 => Seen::FromAbove,
                    _ => Seen::FromSide,
                },
            })
        }
    }
}

/// The box around a model that players walk through, which has no other shape. People see
/// it all the same, and put things on it.
fn around(model: &PlacedModel) -> Option<Brush> {
    let shape = model.shape.as_ref()?;
    if model.solid != Solid::None {
        return None;
    }
    let solid = Solid::Box;
    let model = PlacedModel {
        solid,
        ..model.clone()
    };
    Reach::of([shape.min, shape.max])?.place(&model)
}

fn snap(p: Vec3) -> Vec3 {
    (p / GRID).round() * GRID
}

/// The first surface along a ray. The place stays on it, and is on the grid in the
/// other two directions.
fn surface<'a>(
    brushes: impl Iterator<Item = &'a Brush>,
    from: Vec3,
    direction: Vec3,
) -> Option<Spot> {
    let way = direction * MAX_COORDINATE * 4.0;
    let hits = brushes.filter_map(|brush| brush.hit(from, way));
    let (share, normal) = hits.min_by(|a, b| a.0.total_cmp(&b.0))?;
    let hit = from + way * share;
    let axis = normal.abs().max_position();
    let mut at = snap(hit);
    at[axis] = 0.0;
    at[axis] = normal.dot(hit - at) / normal[axis];
    Some(Spot {
        at,
        out: Vec3::AXES[axis] * normal[axis].signum(),
        normal,
        seen: Seen::OnSurface,
    })
}

/// Where a light goes.
fn light(spot: &Spot) -> Vec3 {
    match spot.seen {
        Seen::OnSurface => spot.at + spot.out * OFF_SURFACE,
        Seen::FromAbove => spot.at + Vec3::Z * OFF_GROUND,
        Seen::FromSide => spot.at,
    }
}

/// Two corners of an area that touches the surface.
fn area(spot: &Spot) -> (Vec3, Vec3) {
    let middle = spot.at + spot.out * AREA / 2.0;
    (middle - AREA / 2.0, middle + AREA / 2.0)
}

/// Behind the last statement that says where it is.
pub fn end(map: &Map) -> usize {
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    let shapes = map.brushes.iter().chain(moving).map(|shape| shape.line);
    let spawns = map.spawns.iter().map(|spawn| spawn.line);
    let entities = map.entities.iter().map(|entity| entity.line);
    let models = map.models.iter().map(|model| model.line);
    let last = shapes
        .chain(spawns)
        .chain(entities)
        .chain(models)
        .flatten()
        .max();
    last.unwrap_or(1) + 1
}

fn light_line(spot: &Spot) -> String {
    let at = numbers(light(spot));
    format!("light at {at}  color 255 255 255  brightness 3  radius 8")
}

fn entity_line(type_name: &str, spot: &Spot, open: &Open, map: &Map) -> String {
    let start = format!("entity {type_name}  name {}", new_name(type_name, map));
    match open.entity_types.get(type_name) {
        Some(t) if let Some(origin) = origin(t) => {
            format!("{start}  {origin} \"{}\"", numbers(spot.at))
        }
        Some(t) if has_area(t) => {
            let (min, max) = area(spot);
            format!(
                "{start}  min \"{}\"  max \"{}\"",
                numbers(min),
                numbers(max)
            )
        }
        _ => start,
    }
}

/// To the millimetre, without -0.
pub fn numbers(p: Vec3) -> String {
    let [x, y, z] = p.to_array().map(|n| (n * 1000.0).round() / 1000.0 + 0.0);
    format!("{x} {y} {z}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::EntityTypes;

    const MAP: &str = "isotope-map 1\nspawn at 1 1 0.5\n\
        box min 0 0 -1 max 8 8 0 texture a\n\
        wedge min 4 0 0 max 8 4 2 texture a rises +x\n\
        entity lamp name lamp-1\nbox min 0 0 4 max 8 8 5 texture a\nlight at 1 1 1 radius 4\n";

    fn types() -> EntityTypes {
        let mut types = EntityTypes::default();
        let vector = |name: &str, properties: &[&str]| {
            let start = EntityType::new(name, "Something");
            let add = |t: EntityType, name: &&str| t.property(*name, Vec3::ZERO, "");
            properties.iter().fold(start, add)
        };
        for entity_type in [
            vector("lamp", &["origin"]),
            vector("zone", &["min", "max"]),
            vector("thought", &[]),
            vector("gate", &["move"]).needs_shapes(),
        ] {
            types.register(entity_type).unwrap();
        }
        types
    }

    /// The line number and the line that a click asks for, after another one.
    fn click(chosen: What, before: Option<At>, at: At) -> Option<(u64, String)> {
        let (map, types) = (map_text::parse(MAP.as_bytes()).unwrap(), types());
        let open = Open {
            folder: "game",
            map_name: "maps/start.map",
            map: Some(&map),
            text: "",
            revision: "1",
            entity_types: &types,
            groups: &[],
            library: &(),
            files: &(),
            visible_marks: &(),
        };
        let mut tool = Place {
            chosen,
            ..Place::default()
        };
        let mut requests = Vec::new();
        let mut press = |action, at, requests: &mut Vec<Request>| {
            let reach = 0.1;
            let has_shift = false;
            let mouse = Mouse {
                action,
                at,
                reach,
                has_shift,
            };
            tool.mouse(&mouse, &open, requests);
        };
        if let Some(before) = before {
            press(Action::Press, before, &mut requests);
            requests.clear();
        }
        press(Action::Move, at, &mut requests);
        assert!(requests.is_empty());
        press(Action::Press, at, &mut requests);
        press(Action::Release, at, &mut requests);
        assert!(requests.len() <= 1);
        let request = requests.pop()?;
        let edit = &request.input["edits"][0];
        let line = edit["insert"][0].as_str().unwrap().to_owned();
        let mut lines: Vec<_> = MAP.lines().collect();
        let number = edit["line"].as_u64().unwrap();
        lines.insert(number as usize - 1, &line);
        map_text::parse(lines.join("\n").as_bytes()).unwrap();
        Some((number, line))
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

    fn entity(name: &str) -> What {
        What::Entity(name.into())
    }

    #[test]
    fn a_click_on_a_surface_places_there() {
        let floor = ray([2.1, 5.9, 3.0], [0.0, 0.0, -1.0]);
        let line = |chosen, at| click(chosen, None, at).unwrap().1;
        assert_eq!(line(What::Spawn, floor), "spawn at 2 6 0  facing 0");
        let light = "  color 255 255 255  brightness 3  radius 8";
        assert_eq!(
            line(What::Light, floor),
            format!("light at 2 6 0.25{light}")
        );
        let ceiling = ray([2.1, 5.9, 3.0], [0.0, 0.0, 1.0]);
        let below = format!("light at 2 6 3.75{light}");
        assert_eq!(line(What::Light, ceiling), below);
        // The first name is taken.
        let lamp = "entity lamp  name lamp-2  origin \"2 6 0\"";
        assert_eq!(line(entity("lamp"), floor), lamp);
        let zone = "entity zone  name zone-1  min \"1.5 5.5 0\"  max \"2.5 6.5 1\"";
        assert_eq!(line(entity("zone"), floor), zone);
        assert_eq!(
            line(entity("thought"), floor),
            "entity thought  name thought-1"
        );
        // On the grid beside the slope, and on the slope in height.
        let slope = ray([5.1, 2.1, 3.0], [0.0, 0.0, -1.0]);
        assert_eq!(line(What::Spawn, slope), "spawn at 5 2 0.5  facing 0");
        assert_eq!(
            click(What::Spawn, None, ray([9.0, 9.0, 3.0], [0.0, 0.0, -1.0])),
            None
        );
    }

    #[test]
    fn what_a_2d_view_does_not_show_comes_from_the_last_place() {
        let above = flat([3.1, 6.9, 0.0], 2);
        let spawn = |before| click(What::Spawn, before, above).unwrap().1;
        assert_eq!(spawn(None), "spawn at 3 7 0.5  facing 0");
        let slope = ray([6.0, 2.0, 3.0], [0.0, 0.0, -1.0]);
        assert_eq!(spawn(Some(slope)), "spawn at 3 7 1  facing 0");
        let front = flat([3.1, 0.0, 2.2], 1);
        let light = |before, at| click(What::Light, before, at).unwrap().1;
        assert!(light(None, above).starts_with("light at 3 7 2.5  "));
        assert!(light(None, front).starts_with("light at 3 1 2.25  "));
        // Several lights from above hang at the same height.
        assert!(light(Some(front), above).starts_with("light at 3 7 2.5  "));
    }

    #[test]
    fn a_new_line_comes_after_the_last_one_with_a_place() {
        let (line, _) = click(What::Spawn, None, flat([2.0; 3], 2)).unwrap();
        assert_eq!(line, 7);
    }

    #[test]
    fn the_list_has_what_needs_no_shapes_and_can_be_searched() {
        let types = types();
        let open = Open {
            folder: "",
            map_name: "",
            map: None,
            text: "",
            revision: "",
            entity_types: &types,
            groups: &["groups/lamps/desk.group".into()],
            library: &(),
            files: &(),
            visible_marks: &(),
        };
        let names = |search: &str| -> Vec<String> {
            let found = choices(&open, search).into_iter();
            found.map(|(what, _)| what.name().into()).collect()
        };
        let all = [
            "light",
            "player start",
            "lamp",
            "thought",
            "zone",
            "lamps/desk",
        ];
        assert_eq!(names(""), all);
        assert_eq!(names(" PLAYER "), ["player start"]);
        // Also in the description.
        assert_eq!(names("shines"), ["light"]);
        assert_eq!(names("saved group"), ["lamps/desk"]);
    }

    #[test]
    fn a_click_places_a_saved_group() {
        let map = map_text::parse(MAP.as_bytes()).unwrap();
        let open = Open {
            folder: "game",
            map_name: "maps/start.map",
            map: Some(&map),
            text: "",
            revision: "1",
            entity_types: &types(),
            groups: &[],
            library: &(),
            files: &(),
            visible_marks: &(),
        };
        let mut tool = Place {
            chosen: What::Group("groups/desk.group".into()),
            ..Place::default()
        };
        let mouse = Mouse {
            action: Action::Press,
            at: ray([2.1, 5.9, 3.0], [0.0, 0.0, -1.0]),
            reach: 0.1,
            has_shift: false,
        };
        let mut requests = Vec::new();
        tool.mouse(&mouse, &open, &mut requests);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].command, "place-group");
        let expected = json!({
            "folder": "game", "map": "maps/start.map", "revision": "1",
            "group": "groups/desk.group", "at": [2.0, 6.0, 0.0],
        });
        assert_eq!(requests[0].input, expected);
    }
}
