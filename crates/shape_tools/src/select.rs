// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Selects anything in a map, alone or together, and moves, turns, scales, copies and
//! deletes it, with the gizmo or by dragging the thing itself.

use crate::aim::{Surface, Target, aimed_at, box_edges, brushes, closest, edges, targets};
use crate::alter::unswitched;
use crate::change::{Axes, Change, changed};
use crate::hold::{ANGLES, Held, Settings, Things, amount, owners, place};
use crate::light::Turning;
use crate::line::{ShapeLine, tidy};
use crate::path::{Bend, bent, new_point, path_line, with_followers};
use crate::pull::{Pull, Pulling};
use crate::select_options::{
    choose_angle, choose_owner, choose_path, hollow, make_volume, save_group,
};
use crate::{COLOR, GROUP, Shared, edits, size};
use editor_api::egui::{Checkbox, Color32, Ui};
use editor_api::{
    Action, At, Gizmo, GizmoKind, Handle, Icon, Key, Line, Mouse, Open, Part, Request, Ribbon,
    RibbonButton, Tool, drop_down, marks, path_lines, rows,
};
use glam::Vec3;
use map_api::{MAX_COORDINATE, Map, PlacedModel, Sprite};
use paths::Path;
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::slice;

pub struct SelectTool {
    shared: Rc<RefCell<Shared>>,
    settings: Settings,
    things: RefCell<Option<Rc<Things>>>,
    /// Someone holds the gizmo, the thing itself or the handle of a spotlight.
    held: Option<Held>,
    grab: Option<Grab>,
    turning: Option<Turning>,
    /// Someone holds the handle of a single value.
    pulling: Option<Pulling>,
    /// What the lines of the selected things said when the button was pressed.
    before: Vec<String>,
    /// What they will say if the mouse lets go of the gizmo, the thing or a single value
    /// now, or why that is not possible.
    result: Option<Changed>,
    /// The point of the selected path that people chose, after the name of the path.
    chosen: Option<(String, usize)>,
    /// While the mouse drags the number.
    angle: Option<f64>,
    /// What people write to save a group.
    group: String,
    /// Why the last click or drag did nothing, and what was selected then. Another tool
    /// can select something else.
    refusal: Option<(BTreeSet<usize>, String)>,
    has_label: bool,
}

/// The new text of each line that changes, or why it can't.
type Changed = Result<BTreeMap<usize, String>, String>;

const CHANGED: &str = "Someone else changed this meanwhile. Drag it again.";
const NOTHING: &str = "Nothing is there that can be selected. Click a shape, a model or a mark.";

/// How far the box around a mark without a size goes, in metres.
const AROUND: f32 = 0.2;

/// The edges of a shape and of its box, which is what can be dragged to resize it.
/// A model gets the box around it, turned with it, a picture the upright box around it, and
/// a mark of something that players can't see a small box.
pub fn outline<'a>(
    map: &'a Map,
    (line, text): (usize, &str),
) -> impl Iterator<Item = [Vec3; 2]> + use<'a> {
    let same = brushes(map).filter(move |brush| brush.line == Some(line));
    let models = map.models.iter().filter(move |m| m.line == Some(line));
    let models = models.filter_map(PlacedModel::around);
    let models = models.flat_map(|around| edges(&around).collect::<Vec<_>>());
    let sides = ShapeLine::new(text).and_then(|shape| shape.bounds());
    let sides = sides.into_iter().flat_map(box_edges);
    let sprites = map.sprites.iter().filter(move |s| s.line == Some(line));
    let pictures = map.marks.iter().filter(move |m| m.line == Some(line));
    let pictures = pictures.map(map_api::Mark::bounds);
    let pictures = pictures.chain(sprites.map(Sprite::bounds));
    let marks = marks(map).into_iter();
    let marks = marks.filter(move |mark| mark.line == Some(line));
    let around = marks.flat_map(|mark| {
        let (min, max) = mark.bounds;
        match min == max {
            true => box_edges((min - AROUND, max + AROUND)).collect(),
            false => mark.edges(map),
        }
    });
    same.flat_map(edges)
        .chain(models)
        .chain(sides)
        .chain(pictures.flat_map(box_edges))
        .chain(around)
}

/// While the button is held.
struct Grab {
    surface: Surface,
    from: Vec3,
    to: Vec3,
    /// Which sides of its box the mouse holds on each axis: -1 for the lower one, 1
    /// for the upper one. If it is 0 on all, the whole shape moves.
    sides: Vec3,
    bounds: Option<(Vec3, Vec3)>,
    /// Shift turns the steps off.
    has_steps: bool,
    /// How far the mouse has to go before this is no click any more.
    reach: f32,
    is_drag: bool,
    /// Whether it was selected before.
    again: bool,
}

/// What dragging a thing itself makes of it.
enum Grabbed {
    Move(Vec3),
    Resize(Vec3, Vec3),
}

impl Grab {
    /// `bounds` is what can be resized.
    fn new(mouse: &Mouse, hit: &Target, again: bool, bounds: Option<(Vec3, Vec3)>) -> Option<Self> {
        let (surface, reach) = match mouse.at {
            At::Flat { along, .. } => {
                let (axis, height) = (along, 0.0);
                (Surface { axis, height }, mouse.reach)
            }
            At::Ray { .. } => (hit.surface, mouse.reach * hit.distance),
        };
        let from = surface.point(mouse.at)?;
        let mut sides = Vec3::ZERO;
        if let Some((min, max)) = bounds {
            // The middle stays free to move it.
            let reach = ((max - min) / 4.0).min(Vec3::splat(reach));
            sides = Vec3::select(from.cmpgt(max - reach), Vec3::ONE, sides);
            sides = Vec3::select(from.cmplt(min + reach), Vec3::NEG_ONE, sides);
            sides[surface.axis] = 0.0;
        }
        Some(Self {
            surface,
            from,
            to: from,
            sides,
            bounds,
            has_steps: true,
            reach,
            is_drag: false,
            again,
        })
    }

    fn result(&self, shared: &Shared) -> Grabbed {
        let snap = |p: Vec3| match self.has_steps {
            true => shared.snap(p),
            false => p.clamp(Vec3::splat(-MAX_COORDINATE), Vec3::splat(MAX_COORDINATE)),
        };
        let way = self.to - self.from;
        let bounds = self.bounds.filter(|_| self.sides != Vec3::ZERO);
        let Some((mut min, mut max)) = bounds else {
            return Grabbed::Move(snap(way));
        };
        // It never gets thinner than that, or turned inside out.
        let thin = (max - min).min(Vec3::splat(shared.grid));
        let low = snap(min + way).min(max - thin);
        let high = snap(max + way).max(min + thin);
        min = Vec3::select(self.sides.cmplt(Vec3::ZERO), low, min);
        max = Vec3::select(self.sides.cmpgt(Vec3::ZERO), high, max);
        Grabbed::Resize(min, max)
    }
}

impl SelectTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self {
            shared,
            settings: Settings::default(),
            things: RefCell::default(),
            held: None,
            grab: None,
            turning: None,
            pulling: None,
            before: Vec::new(),
            result: None,
            chosen: None,
            angle: None,
            group: String::new(),
            refusal: None,
            has_label: true,
        }
    }

    /// What is selected. None if that is nothing.
    fn things(&self, open: &Open) -> Option<Rc<Things>> {
        let lines: BTreeSet<usize> = self.shared.borrow().all_found(open).into_keys().collect();
        let mut things = self.things.borrow_mut();
        things.take_if(|things| lines.is_empty() || !things.are(open, &lines, self.settings));
        if things.is_none() && !lines.is_empty() {
            *things = Things::new(open, lines, self.settings).map(Rc::new);
        }
        things.clone()
    }

    /// The chosen point, if only its path is selected: the line, what that says, and the
    /// number of the point.
    fn chosen<'a>(&self, open: &Open<'a>) -> Option<(usize, &'a str, usize)> {
        let (name, point) = self.chosen.as_ref()?;
        let (line, shape) = self.only_path(open)?;
        let is_there = shape.path_name() == Some(name) && *point < shape.path_points().len();
        is_there.then_some((line, shape.text, *point))
    }

    /// The only thing that is selected, if it is a path.
    fn only_path<'a>(&self, open: &Open<'a>) -> Option<(usize, ShapeLine<'a>)> {
        let found = self.shared.borrow().all_found(open);
        let (&line, &text) = found.first_key_value().filter(|_| found.len() == 1)?;
        Some((line, path_line(text)?))
    }

    /// The handles for what is selected, or for the chosen point of a path.
    fn free_gizmo(&self, open: &Open) -> Option<Gizmo> {
        let Some((_, text, point)) = self.chosen(open) else {
            return self.things(open)?.gizmo;
        };
        self.settings.kind?;
        let place = path_line(text)?.path_points()[point].place;
        Some(Gizmo::new(place, GizmoKind::Move))
    }

    /// Adds a point to the selected path where someone clicked its line.
    fn add_point(&mut self, mouse: &Mouse, map: &Map, open: &Open) -> Option<Request> {
        let (line, shape) = self.only_path(open)?;
        let named = map.paths.iter().find(|path| path.line == Some(line))?;
        let near = path_lines(&named.path).into_iter().filter_map(|edge| {
            let at = closest(edge, mouse.at);
            Some((aimed_at(mouse, line, at)?.0, at))
        });
        let (_, at) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
        let (point, at) = new_point(&named.path, at);
        match bent(shape.text, Bend::Add { point, at }) {
            Ok(new) => {
                self.chosen = Some((named.name.clone(), point));
                let new = BTreeMap::from([(line, new)]);
                Some(self.shared.borrow_mut().write(open, new))
            }
            Err(why) => {
                self.refuse(open, format!("No point fits there: {why}."));
                None
            }
        }
    }

    /// Lets go of everything without changing it. Returns whether someone held something.
    fn let_go(&mut self) -> bool {
        self.result = None;
        let held = self.held.take().is_some();
        let grab = self.grab.take().is_some();
        let pulling = self.pulling.take().is_some();
        self.turning.take().is_some() || held || grab || pulling
    }

    /// The handles for single values that can be seen now. Only the one that someone drags.
    fn pulls<'a>(&'a self, things: &'a Things) -> &'a [Pull] {
        if let Some(new) = self
            .pulling
            .as_ref()
            .and_then(|pulling| pulling.new.as_ref())
        {
            return slice::from_ref(new);
        }
        let is_turning = self.turning.as_ref().is_some_and(|turning| turning.is_drag);
        match self.result.is_some() || is_turning {
            true => &[],
            false => &things.pulls,
        }
    }

    fn refuse(&mut self, open: &Open, why: impl Into<String>) {
        let lines = self.shared.borrow().all_found(open).into_keys().collect();
        self.refusal = Some((lines, why.into()));
    }

    /// What the lines of all that is selected say now.
    fn texts(&self, open: &Open) -> Vec<String> {
        let things = self.things(open);
        let lines = open.text.lines().enumerate();
        let lines =
            lines.filter(|(i, _)| things.as_ref().is_some_and(|t| t.all.contains(&(i + 1))));
        lines.map(|(_, text)| text.into()).collect()
    }

    /// What letting go would do now. None if nobody drags the gizmo, a thing or a value.
    fn changed(&self, open: &Open) -> Option<Changed> {
        let things = self.things(open)?;
        let at = (open.map?, open.text);
        let changed =
            |change, around| changed(&things.lines, at, open.entity_types, change, around);
        if let Some(held) = self.held.as_ref().filter(|held| held.is_drag) {
            if let Some((line, text, point)) = self.chosen(open) {
                let Some(Change::Move(by)) = held.change else {
                    return None;
                };
                let to = tidy(held.gizmo.at) + tidy(by);
                let new = bent(text, Bend::Move { point, to });
                return Some(new.map(|new| BTreeMap::from([(line, new)])));
            }
            return Some(changed(held.change.as_ref()?, held.gizmo.at));
        }
        let shared = self.shared.borrow();
        if let Some(pulling) = self.pulling.as_ref().filter(|pulling| pulling.is_drag) {
            let (line, shape) = shared.held(open)?;
            let new = pulling.written(&shape)?;
            let new = (new != shape.text).then_some((line, new));
            return Some(Ok(new.into_iter().collect()));
        }
        match self
            .grab
            .as_ref()
            .filter(|grab| grab.is_drag)?
            .result(&shared)
        {
            Grabbed::Move(by) => Some(changed(&Change::Move(by), Vec3::ZERO)),
            Grabbed::Resize(min, max) => {
                let (line, shape) = shared.held(open)?;
                let new = shape.resized(min, max);
                let new = (new != shape.text).then_some((line, new));
                Some(Ok(new.into_iter().collect()))
            }
        }
    }

    /// Runs when someone lets go after a drag.
    fn finish(&mut self, open: &Open) -> Option<Request> {
        // The newest version, also if someone else changed the map meanwhile.
        let result = self.changed(open);
        let is_same = self.texts(open) == self.before;
        self.let_go();
        if !is_same {
            self.refuse(open, CHANGED);
            return None;
        }
        let new = match result? {
            Ok(new) if new.is_empty() => return None,
            Ok(new) => new,
            Err(why) => {
                self.refuse(open, why);
                return None;
            }
        };
        let mut shared = self.shared.borrow_mut();
        let only = new.values().next().filter(|_| shared.selected.len() == 1);
        let only = only.and_then(|text| ShapeLine::new(text));
        // The line of an arch says how large its whole ring is, also where that isn't there.
        let only = only.filter(|shape| shape.kind != "arch");
        if let Some(bounds) = only.and_then(|shape| shape.bounds()) {
            shared.last = bounds;
        }
        Some(shared.write(open, new))
    }

    fn press(&mut self, mouse: &Mouse, map: &Map, open: &Open) {
        self.chosen = None;
        let hits = targets(map, mouse, open.visible_marks);
        if hits.is_empty() {
            self.refusal = Some((BTreeSet::new(), NOTHING.into()));
        }
        let things = self.things(open);
        let mut shared = self.shared.borrow_mut();
        let mut old = shared.all_found(open);
        let owners = owners(map);
        // The line that is selected if this shape is.
        let selected = |line: usize| {
            let owner = owners.get(&line).copied();
            [Some(line), owner]
                .into_iter()
                .flatten()
                .find(|line| old.contains_key(line))
        };
        if mouse.has_shift {
            if let Some(hit) = hits.first() {
                shared.toggle(selected(hit.line).unwrap_or(hit.line), open);
            }
            return;
        }
        if old.len() == 1
            && let Some((&line, text)) = old.first_key_value()
            && let Some(light) = ShapeLine::new(text)
        {
            self.turning = Turning::new(mouse, (line, &light));
            if self.turning.is_none() {
                self.pulling = things.and_then(|things| Pulling::new(mouse, &things.pulls));
            }
            if self.turning.is_some() || self.pulling.is_some() {
                self.refusal = None;
                let point = self.pulling.as_ref().and_then(Pulling::point);
                let name = light.path_name().map(String::from);
                self.chosen = name.zip(point);
                return shared.select([line], open);
            }
        }
        let found = hits.iter().find_map(|hit| Some((hit, selected(hit.line)?)));
        let Some((hit, line)) = found else {
            let hit = hits.first();
            self.grab = hit.and_then(|hit| Grab::new(mouse, hit, false, None));
            return shared.select(hit.map(|hit| hit.line), open);
        };
        let text = old.remove(&line).filter(|_| old.is_empty());
        let bounds = text.and_then(|text| ShapeLine::new(text)?.bounds());
        self.grab = Grab::new(mouse, hit, true, bounds);
        shared.select(old.into_keys().chain([line]), open);
    }

    /// After a press without a drag.
    fn click(&mut self, mouse: &Mouse, map: &Map, open: &Open) -> Option<Request> {
        let pulling = self.pulling.take();
        if pulling.as_ref().and_then(Pulling::point).is_some() {
            return None;
        }
        let is_pulling = pulling.is_some();
        let is_handle = self.turning.take().is_some() || is_pulling;
        let grab = self.grab.take();
        if !is_handle && !grab.is_some_and(|grab| grab.again) {
            return None;
        }
        if self.only_path(open).is_some() {
            return self.add_point(mouse, map, open);
        }
        let mut shared = self.shared.borrow_mut();
        if shared.selected.len() > 1 {
            let one = shared.found(open).map(|(line, _)| line);
            shared.select(one, open);
            return None;
        }
        // After a shape comes its whole entity, and then what is behind it.
        let owners = owners(map);
        let mut lines = Vec::new();
        for hit in targets(map, mouse, open.visible_marks) {
            let both = [Some(hit.line), owners.get(&hit.line).copied()];
            for line in both.into_iter().flatten() {
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
        // Beside everything, a square is all that was clicked.
        if !is_pulling || !lines.is_empty() {
            shared.select_next(lines.into_iter(), open);
        }
        None
    }

    /// The buttons that choose what the gizmo does.
    fn choose_handles(&mut self, ui: &mut Ui, things: Option<&Things>) {
        for (kind, icon, name, hint) in KINDS {
            let is_on = self.settings.kind == Some(kind);
            let button = ui.add(RibbonButton::new(icon, name).choice(is_on));
            if button.on_hover_text(hint).clicked() {
                self.settings.kind = (!is_on).then_some(kind);
            }
        }
        rows(ui, |ui| {
            let is_scale = self.settings.kind == Some(GizmoKind::Scale);
            let has_own = things.is_some_and(|things| things.has_own_axes);
            let mut is_own = has_own && (is_scale || self.settings.axes == Axes::Own);
            let why = match has_own {
                true => "A shape always gets larger or smaller along its own axes",
                false => "Only for a single shape or model that is turned",
            };
            let own = Checkbox::new(&mut is_own, "Own axes");
            let own = ui.add_enabled(has_own && !is_scale, own).on_hover_text(
                "Moves and turns it along the axes of the shape itself, not those of the map \
                 (key X)",
            );
            if own.on_disabled_hover_text(why).clicked() {
                self.switch_axes();
            }
            ui.checkbox(&mut self.has_label, "Show size")
                .on_hover_text("Shows beside the selected thing what and how large it is");
        });
    }

    /// The lists of steps for the gizmo, and for dragging the thing itself.
    fn choose_steps(&mut self, ui: &mut Ui) {
        rows(ui, |ui| {
            let angle = self.settings.angle;
            let hint = "How far something turns at once, with the rings and the buttons. Shift \
                        turns a ring without steps.";
            drop_down(ui, &format!("Turn by {angle}°"), hint, |ui| {
                for angle in ANGLES {
                    let choice =
                        ui.selectable_value(&mut self.settings.angle, angle, format!("{angle}°"));
                    if choice.on_hover_text(hint).clicked() {
                        ui.close();
                    }
                }
            });
            self.shared.borrow_mut().choose_grid(ui, "Move by");
        });
    }

    /// Turns what is selected to the left or right by one step, seen from above.
    fn turn(&mut self, to_left: bool, open: &Open) -> Option<Request> {
        let things = self.things(open)?;
        let degrees = self.step_of(&things);
        if degrees == 90.0
            && let [(line, text)] = self.found(open)[..]
            && let Some(shape) = ShapeLine::new(text).filter(is_shape_or_model)
        {
            // This keeps the sides on the grid, and the numbers short.
            let mut shared = self.shared.borrow_mut();
            let new = shape.turned(to_left, shared.grid)?;
            return Some(shared.replace(open, line, &[new]));
        }
        let (axis, around) = (Vec3::Z, things.middle.unwrap_or_default());
        let degrees = if to_left { degrees } else { -degrees };
        let change = Change::Rotate { axis, degrees };
        let at = (open.map?, open.text);
        match changed(&things.lines, at, open.entity_types, &change, around) {
            Ok(new) => Some(self.shared.borrow_mut().write(open, new)),
            Err(why) => {
                self.refuse(open, why);
                None
            }
        }
    }

    /// In degrees.
    fn step_of(&self, things: &Things) -> f64 {
        match things.only_quarters {
            true => 90.0,
            false => self.settings.angle,
        }
    }

    fn found<'a>(&self, open: &Open<'a>) -> Vec<(usize, &'a str)> {
        self.shared.borrow().all_found(open).into_iter().collect()
    }

    /// What people need less often.
    fn more(
        &mut self,
        ui: &mut Ui,
        open: &Open,
        things: &Things,
        one: Option<&(usize, ShapeLine)>,
        requests: &mut Vec<Request>,
    ) {
        let mut shared = self.shared.borrow_mut();
        let owners = open.map.map(owners).unwrap_or_default();
        if things.lines.iter().any(|line| owners.contains_key(line)) {
            let button = ui.button("Whole entity");
            let hint = "Selects all shapes and lights of the same entity, such as a door, so that \
                        they move together. Another click on a selected shape does so too.";
            if button.on_hover_text(hint).clicked() {
                let whole = things.lines.iter();
                let whole = whole.map(|line| owners.get(line).unwrap_or(line));
                let whole: BTreeSet<usize> = whole.copied().collect();
                shared.select(whole, open);
                return ui.close();
            }
            ui.separator();
        }
        match one.and_then(|(line, shape)| Some((*line, shape, shape.angle()?))) {
            Some((line, shape, old)) => {
                // What someone writes for one shape must not count for the next.
                let new = ui.push_id(line, |ui| choose_angle(ui, &mut self.angle, old));
                if let Some(new) = new.inner {
                    requests.push(shared.replace(open, line, &[shape.with_angle(new)]));
                }
                ui.separator();
            }
            None => self.angle = None,
        }
        if let Some((line, shape)) = one
            && is_shape_or_model(shape)
            && shape.kind != "model"
        {
            make_volume(ui, &mut shared, open, (*line, shape), requests);
            ui.separator();
        }
        let all: Vec<usize> = things.all.iter().copied().collect();
        save_group(ui, &mut self.group, open, &all, requests);
    }

    /// The buttons that turn what is selected.
    fn turn_buttons(
        &mut self,
        ui: &mut Ui,
        things: &Things,
        open: &Open,
        requests: &mut Vec<Request>,
    ) {
        let step = self.step_of(things);
        let why = "This looks the same from every side, or can't be turned";
        for (icon, side, to_left) in [
            (Icon::Reset, "Left", true),
            (Icon::TurnRight, "Right", false),
        ] {
            let name = format!("{side} {step}°");
            let button = ui.add_enabled(things.turns, RibbonButton::new(icon, &name));
            let hint = match things.only_quarters {
                true => "Turns it, seen from above. It only turns by 90 degrees.",
                false => "Turns it, seen from above. Choose how far with Turn by.",
            };
            let button = button.on_hover_text(hint).on_disabled_hover_text(why);
            if button.clicked() {
                requests.extend(self.turn(to_left, open));
            }
        }
    }

    fn switch_axes(&mut self) {
        self.settings.axes = match self.settings.axes {
            Axes::World => Axes::Own,
            Axes::Own => Axes::World,
        };
    }
}

const KINDS: [(GizmoKind, Icon, &str, &str); 3] = [
    (
        GizmoKind::Move,
        Icon::Move,
        "Move",
        "Shows arrows that move what is selected (key W). Another click hides them, if they are in \
         the way of something small (key Q).",
    ),
    (
        GizmoKind::Rotate,
        Icon::Rotate,
        "Turn",
        "Shows rings that turn what is selected around its middle (key E). Another click hides \
         them (key Q).",
    ),
    (
        GizmoKind::Scale,
        Icon::Scale,
        "Scale",
        "Shows cubes that make what is selected larger or smaller (key R). Another click hides \
         them (key Q).",
    ),
];

fn is_shape_or_model(shape: &ShapeLine) -> bool {
    !["light", "sprite", "mark", "spawn", "entity"].contains(&shape.kind)
}

/// What the title of its buttons says about a line, such as "door, line 7".
fn called(line: usize, text: &str) -> String {
    let mut words = text.split_whitespace();
    let kind = words.next().unwrap_or_default();
    let kind = match kind {
        "entity" => words.next().unwrap_or(kind),
        _ => kind,
    };
    format!("{kind}, line {line}")
}

/// The same for the place that a spotlight points to.
fn turned(shared: &Shared, open: &Open, turning: &Turning) -> Option<(usize, String)> {
    let (line, light) = shared.held(open)?;
    let new = light.pointed_at(turning.to?);
    (new != light.text).then_some((line, new))
}

impl Tool for SelectTool {
    fn name(&self) -> &str {
        "Select"
    }

    fn icon(&self) -> Icon {
        Icon::Pointer
    }

    fn group(&self) -> &str {
        GROUP
    }

    fn hint(&self) -> &str {
        "Selects shapes, models, water, lights, paths and entities. Click one, and drag it to move it. \
         Shift and a click selects several, and Delete removes them."
    }

    fn next_step(&self, open: &Open) -> String {
        if let Some(Err(why)) = &self.result {
            return format!("This is not possible: {why}");
        }
        let things = self.things(open);
        if let Some(held) = self.held.as_ref().filter(|held| held.is_drag)
            && let (Some(change), Some(things)) = (&held.change, &things)
        {
            let new = self.result.as_ref().and_then(|result| result.as_ref().ok());
            let amount = new.map_or_else(String::new, |new| amount(change, things, new));
            let what = match change {
                Change::Move(_) => format!("Let go to move it by {amount}."),
                Change::Rotate { .. } | Change::Place { .. } => {
                    format!("Let go to turn it by {amount}.")
                }
                Change::Scale { .. } => format!("{amount}. Let go to resize it."),
            };
            return what + " Hold Shift to go without steps. Escape cancels.";
        }
        if let Some(new) = self
            .pulling
            .as_ref()
            .and_then(|pulling| pulling.new.as_ref())
        {
            if let Some(why) = self.pulling.as_ref().and_then(|p| p.refusal.as_ref()) {
                return format!("This is not possible: {why}. Let go to keep the last that was.");
            }
            let (name, amount) = (new.name(), new.amount());
            return format!(
                "Let go to change {name} to {amount}. Hold Shift to go without steps. Escape cancels."
            );
        }
        let shared = self.shared.borrow();
        if let Some(grab) = self.grab.as_ref().filter(|grab| grab.is_drag) {
            return match grab.result(&shared) {
                Grabbed::Resize(min, max) => format!("{}. Let go to resize it.", size((min, max))),
                Grabbed::Move(by) => {
                    format!("Let go to move it by {} m.", crate::numbers(by).join(" "))
                }
            };
        }
        if self.turning.as_ref().is_some_and(|turning| turning.is_drag) {
            return "Let go to let it shine there.".into();
        }
        let found = shared.all_found(open);
        if let Some((lines, why)) = &self.refusal
            && lines.iter().eq(found.keys())
        {
            return why.clone();
        }
        let Some(things) = things else {
            return "Click a shape, a model or a mark to select it. Shift and a click selects several."
                .into();
        };
        if self.chosen(open).is_some() {
            return "Drag the square to move this point, or an arrow to move it along one axis. \
                    Delete removes it, and Escape goes back to the whole path."
                .into();
        }
        if self.only_path(open).is_some() {
            return "Drag a square to move a point, and a blue one to change the radius of a \
                    bend. Click the line to add a point, or drag it to move all. Delete removes \
                    the path and what follows it."
                .into();
        }
        let kind = things.gizmo.map(|gizmo| gizmo.kind);
        let handles = match kind {
            _ if things.refusal.is_some() => things.refusal.as_deref().unwrap_or_default(),
            Some(GizmoKind::Rotate) if things.only_quarters => {
                "Drag a ring to turn it. It only turns by 90 degrees."
            }
            Some(GizmoKind::Rotate) => "Drag a ring to turn it.",
            Some(GizmoKind::Scale) => "Drag a cube to make it larger or smaller.",
            Some(GizmoKind::Move) => "Drag an arrow to move it along one axis.",
            None => "",
        };
        let one = found.values().next().filter(|_| found.len() == 1);
        let shape = one.and_then(|text| ShapeLine::new(text));
        let is_spot = shape.as_ref().is_some_and(|shape| shape.spot().is_some());
        let step = match shape.map(|shape| shape.bounds().is_some()) {
            _ if found.len() > 1 => {
                let count = found.len();
                &format!("{count} selected. Drag one to move all, or click one to keep only it.")
            }
            _ if is_spot => "Drag its mark to move it, or the square where it shines to turn it.",
            Some(true) => "Drag its middle to move it, or an edge or a corner to resize it.",
            _ if things.middle.is_none() => {
                "It has no place in the map. Properties shows its values."
            }
            _ => "Drag it to move it. Another click selects what is behind it.",
        };
        let mut names: Vec<&str> = things.pulls.iter().map(Pull::name).collect();
        names.dedup();
        let squares = match names.is_empty() {
            true => String::new(),
            false => format!(" Drag a small square to change its {}.", names.join(" or ")),
        };
        format!("{handles} {step}{squares}").trim_start().into()
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        let Some(map) = open.map else {
            return;
        };
        match mouse.action {
            Action::Move => {}
            Action::Press => {
                self.let_go();
                self.refusal = None;
                let gizmo = self.free_gizmo(open);
                self.held = gizmo.and_then(|gizmo| Held::new(mouse, gizmo));
                if self.held.is_none() {
                    self.press(mouse, map, open);
                }
                self.before = self.texts(open);
            }
            Action::Drag => {
                let things = self.things(open);
                let shared = self.shared.borrow();
                if let Some(turning) = &mut self.turning
                    && let Some((_, light)) = shared.held(open)
                {
                    turning.drag(mouse, map, &light, &shared);
                }
                if let (Some(held), Some(things)) = (&mut self.held, things) {
                    held.drag(mouse, &things, self.settings, shared.grid);
                }
                if let Some(pulling) = &mut self.pulling {
                    pulling.drag(mouse, shared.grid, self.settings.angle);
                }
                if let Some(grab) = &mut self.grab
                    && let Some(point) = grab.surface.point(mouse.at)
                {
                    grab.to = point;
                    grab.has_steps = !mouse.has_shift;
                    grab.is_drag |= grab.from.distance(point) > grab.reach;
                }
                drop(shared);
                self.result = self.changed(open);
            }
            Action::Release => {
                if let Some(turning) = self.turning.take_if(|turning| turning.is_drag) {
                    let mut shared = self.shared.borrow_mut();
                    if let Some((line, new)) = turned(&shared, open, &turning) {
                        requests.push(shared.replace(open, line, &[new]));
                    }
                } else if self.grab.as_ref().is_some_and(|grab| grab.is_drag)
                    || self.held.as_ref().is_some_and(|held| held.is_drag)
                    || self.pulling.as_ref().is_some_and(|pulling| pulling.is_drag)
                {
                    requests.extend(self.finish(open));
                } else if let Some(held) = self.held.take() {
                    // A click goes through the gizmo to what is under it.
                    if !targets(map, mouse, open.visible_marks).is_empty() {
                        self.press(&held.start, map, open);
                        requests.extend(self.click(mouse, map, open));
                    }
                } else {
                    requests.extend(self.click(mouse, map, open));
                }
            }
        }
    }

    fn key(&mut self, key: Key, _: &Open, _: &mut Vec<Request>) -> bool {
        if key == Key::Escape {
            return self.let_go() || self.chosen.take().is_some();
        }
        let kind = match key {
            Key::Letter('Q') => None,
            Key::Letter('W') => Some(GizmoKind::Move),
            Key::Letter('E') => Some(GizmoKind::Rotate),
            Key::Letter('R') => Some(GizmoKind::Scale),
            Key::Letter('X') => {
                if self.held.is_none() {
                    self.switch_axes();
                }
                return true;
            }
            _ => return false,
        };
        // Whoever drags something finishes that first.
        if self.held.is_none() {
            self.settings.kind = kind;
        }
        true
    }

    fn gizmo(&self, open: &Open) -> Option<(Gizmo, Option<Part>)> {
        if let Some(held) = &self.held {
            let mut gizmo = held.gizmo;
            if let (Some(Change::Move(by)), Some(Ok(_))) = (&held.change, &self.result) {
                gizmo.at += *by;
            }
            return Some((gizmo, Some(held.part)));
        }
        let is_free = self.result.is_none() && !self.turning.as_ref().is_some_and(|t| t.is_drag);
        Some((self.free_gizmo(open).filter(|_| is_free)?, None))
    }

    fn label(&self, open: &Open) -> Option<(Vec3, String)> {
        let things = self.things(open).filter(|_| self.has_label)?;
        let mut middle = things.middle?;
        if self.chosen(open).is_some() {
            middle = self.held.as_ref().map_or(middle, |held| held.gizmo.at);
        }
        let Some(result) = &self.result else {
            return Some((middle, things.label.clone()));
        };
        let new = result.as_ref().ok()?;
        if let Some(held) = &self.held {
            let change = held.change.as_ref()?;
            return Some((
                place(change, &held.gizmo, middle),
                amount(change, &things, new),
            ));
        }
        if let Some(pull) = self
            .pulling
            .as_ref()
            .and_then(|pulling| pulling.new.as_ref())
        {
            let text = format!("{} {}", pull.name(), pull.amount());
            return Some((pull.handle().at, text));
        }
        match self.grab.as_ref()?.result(&self.shared.borrow()) {
            Grabbed::Move(by) => Some((middle + by, amount(&Change::Move(by), &things, new))),
            Grabbed::Resize(min, max) => Some(((min + max) / 2.0, size((min, max)))),
        }
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let (Some(map), Some(things)) = (open.map, self.things(open)) else {
            return;
        };
        let mut add = |ends| lines.push(Line { ends, color: COLOR });
        let is_fine = matches!(self.result, Some(Ok(_)));
        let grabbed = self.grab.as_ref().filter(|_| is_fine);
        let mut by = Vec3::ZERO;
        match grabbed.map(|grab| grab.result(&self.shared.borrow())) {
            Some(Grabbed::Resize(min, max)) => return box_edges((min, max)).for_each(add),
            Some(Grabbed::Move(way)) => by = way,
            None => {}
        }
        if let (Some((line, ..)), Some(Ok(new))) = (self.chosen(open), &self.result) {
            let shape = new.get(&line).and_then(|text| path_line(text));
            let path = shape.map(|shape| Path::new(&shape.path_points(), shape.is_closed()));
            if let Some(Ok(path)) = path
                && self.held.is_some()
            {
                return path_lines(&path).into_iter().for_each(add);
            }
        }
        let held = self.held.as_ref().filter(|_| is_fine);
        let change = held.and_then(|held| Some((held.change?, held.gizmo)));
        let place = |p| match &change {
            Some((change, gizmo)) => place(change, gizmo, p),
            None => p + by,
        };
        let texts = open.text.lines().enumerate().map(|(i, text)| (i + 1, text));
        for found in texts.filter(|(line, _)| things.all.contains(line)) {
            outline(map, found).for_each(|ends| add(ends.map(place)));
        }
        let is_held = self.pulling.as_ref().is_some_and(|p| p.new.is_some());
        for pull in self.pulls(&things) {
            pull.draw(map, &things.all, is_held, lines);
        }
    }

    fn handles(&self, open: &Open, handles: &mut Vec<Handle>) {
        if let Some(things) = self.things(open) {
            let chosen = self.chosen(open).map(|(.., point)| point);
            handles.extend(self.pulls(&things).iter().map(|pull| {
                let handle = pull.handle();
                match pull {
                    Pull::Path(on) if Some(on.point) == chosen && !on.is_bend() => Handle {
                        color: Color32::WHITE,
                        ..handle
                    },
                    _ => handle,
                }
            }));
        }
    }

    fn options(&mut self, ribbon: &mut Ribbon, open: &Open, requests: &mut Vec<Request>) {
        let things = self.things(open);
        ribbon.group("Drag to", |ui| self.choose_handles(ui, things.as_deref()));
        ribbon.group("Steps", |ui| self.choose_steps(ui));
        let found = self.found(open);
        let Some(things) = things.filter(|_| !found.is_empty()) else {
            self.angle = None;
            return;
        };
        let title = match found[..] {
            [(line, text)] => format!("Selected: {}", called(line, text)),
            _ => format!("Selected: {} things", found.len()),
        };
        let mut refused = None;
        ribbon.group(&title, |ui| {
            let copy = ui.add(RibbonButton::new(Icon::Copy, "Copy"));
            let hint = "Puts a copy next to what is selected, towards +X, and selects that instead";
            if copy.on_hover_text(hint).clicked() {
                requests.extend(self.shared.borrow_mut().copy(open));
            }
            self.turn_buttons(ui, &things, open, requests);
            let one = match found[..] {
                [(line, text)] => ShapeLine::new(text).map(|shape| (line, shape)),
                _ => None,
            };
            let shape = one.as_ref().filter(|(_, shape)| is_shape_or_model(shape));
            let shape = shape.filter(|(_, shape)| shape.kind != "model");
            let shape = shape.map(|(line, shape)| (*line, shape));
            if let Some(shape) = shape {
                hollow(ui, &mut self.shared.borrow_mut(), open, shape, requests);
            }
            let all = found.iter().copied().collect();
            choose_owner(ui, &mut self.shared.borrow_mut(), open, &all, requests);
            refused = choose_path(ui, &mut self.shared.borrow_mut(), open, &all, requests);
            let hint = "An exact angle, and making a group, water, a ladder or a force of what is \
                        selected";
            RibbonButton::new(Icon::Dots, "More").list(ui, hint, |ui| {
                self.more(ui, open, &things, one.as_ref(), requests);
            });
        });
        if let Some(why) = refused {
            self.refuse(open, why);
        }
    }

    fn delete(&mut self, open: &Open, requests: &mut Vec<Request>) {
        if let Some((line, text, point)) = self.chosen(open)
            && let Some(shape) = path_line(text)
            && shape.path_points().len() > 2 + usize::from(shape.is_closed())
        {
            self.let_go();
            self.chosen = None;
            match bent(text, Bend::Remove { point }) {
                Ok(new) => {
                    let new = BTreeMap::from([(line, new)]);
                    requests.push(self.shared.borrow_mut().write(open, new));
                }
                Err(why) => self.refuse(open, format!("This point can't go: {why}.")),
            }
            return;
        }
        let things = self.things(open);
        let (Some(things), Some(map)) = (things, open.map) else {
            self.shared.borrow_mut().selected.clear();
            self.let_go();
            return;
        };
        // Nothing can follow a path that is gone.
        let lines = with_followers(map, &things.all);
        // What it switched stays on.
        let free = unswitched((map, open.text), &lines).into_iter();
        let free = free.map(|(line, text)| json!({ "line": line, "remove": 1, "insert": [text] }));
        let gone = lines
            .iter()
            .map(|line| json!({ "line": line, "remove": 1 }));
        let changes: Vec<_> = gone.chain(free).collect();
        if !changes.is_empty() {
            requests.push(edits(open, changes));
        }
        self.shared.borrow_mut().selected.clear();
        self.let_go();
    }

    fn selected(&self, open: &Open) -> Option<usize> {
        let mut shared = self.shared.borrow_mut();
        shared.follow(open);
        shared.found(open).map(|(line, _)| line)
    }

    fn chosen_point(&self, open: &Open) -> Option<usize> {
        self.chosen(open).map(|(.., point)| point)
    }

    fn selection(&self, open: &Open) -> Vec<usize> {
        let mut shared = self.shared.borrow_mut();
        shared.follow(open);
        let found = shared.selected.iter().filter_map(|s| s.find(open));
        found.map(|(line, _)| line).collect()
    }

    fn select(&mut self, lines: &[usize], open: &Open) {
        self.let_go();
        (self.refusal, self.chosen) = (None, None);
        self.shared.borrow_mut().select(lines.iter().copied(), open);
    }

    fn dragged_light(&self, open: &Open) -> Option<(usize, String)> {
        let new = match (&self.turning, &self.result) {
            (Some(turning), _) => turned(&self.shared.borrow(), open, turning),
            (_, Some(Ok(new))) if new.len() == 1 => new
                .first_key_value()
                .map(|(line, text)| (*line, text.clone())),
            _ => None,
        };
        new.filter(|(_, text)| ShapeLine::new(text).is_some_and(|shape| shape.kind == "light"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_api::{Mark, VisibleMarks};
    use world::EntityTypes;

    const MAP: &str = "isotope-map 1\nspawn at 1 1 0\n\
        box min 0 0 -1 max 8 8 0 texture a\nbox min 2 0 0 max 3 8 4 texture a\n\
        light at 5 1 1.5 radius 4 # lamp\nlight at 5 1 3 radius 4\n\
        entity trigger min \"4 4 0\" max \"6 6 1\"\n\
        entity door name gate origin \"7 7 1\"\nbox min 6 7 0 max 7 8 2 texture a entity gate\n";

    /// Runs `act` with the map that `text` is.
    fn with<T>(text: &str, act: impl FnOnce(&Open) -> T) -> T {
        let map = map_text::parse(text.as_bytes()).unwrap();
        act(&Open {
            folder: "game",
            map_name: "maps/start.map",
            map: Some(&map),
            text,
            revision: text,
            entity_types: &EntityTypes::default(),
            groups: &[],
            library: &(),
            files: &(),
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        })
    }

    fn tool() -> SelectTool {
        SelectTool::new(Rc::default())
    }

    /// Returns the edits that the tool asks for.
    fn drag(tool: &mut SelectTool, open: &Open, from: At, to: At) -> Vec<serde_json::Value> {
        let requests = drag_with(tool, open, false, from, to);
        let edits = requests.into_iter().map(|r| r.input["edits"][0].clone());
        edits.collect()
    }

    fn drag_with(
        tool: &mut SelectTool,
        open: &Open,
        has_shift: bool,
        from: At,
        to: At,
    ) -> Vec<Request> {
        let mut requests = Vec::new();
        for (action, at) in [
            (Action::Press, from),
            (Action::Drag, to),
            (Action::Release, to),
        ] {
            let mouse = Mouse {
                action,
                at,
                reach: 0.01,
                has_shift,
            };
            tool.mouse(&mouse, open, &mut requests);
        }
        requests
    }

    /// What is selected after clicks with Shift on these places from above.
    fn select(tool: &mut SelectTool, open: &Open, places: &[(f32, f32)]) -> Vec<usize> {
        for (x, y) in places {
            assert!(drag_with(tool, open, true, above(*x, *y), above(*x, *y)).is_empty());
        }
        tool.shared.borrow().all_found(open).into_keys().collect()
    }

    fn apply(open: &Open, request: &Request) -> String {
        assert_eq!(request.command, "edit-map");
        let mut lines: Vec<String> = open.text.lines().map(String::from).collect();
        for edit in request.input["edits"].as_array().unwrap().iter().rev() {
            let start = edit["line"].as_u64().unwrap() as usize - 1;
            let end = start + edit["remove"].as_u64().unwrap_or(0) as usize;
            let new = edit["insert"].as_array().into_iter().flatten();
            let new: Vec<_> = new.map(|line| line.as_str().unwrap().to_owned()).collect();
            lines.splice(start..end, new);
        }
        lines.join("\n") + "\n"
    }

    fn above(x: f32, y: f32) -> At {
        let point = Vec3::new(x, y, 0.0);
        At::Flat { point, along: 2 }
    }

    /// From one place in the 3D view to another.
    fn ray(from: [f32; 3], to: [f32; 3]) -> At {
        let (from, to) = (Vec3::from(from), Vec3::from(to));
        let direction = (to - from).normalize();
        At::Ray { from, direction }
    }

    #[test]
    fn the_twin_of_a_line_that_changes_is_not_selected_instead() {
        let lamp = "light at 5 1 5 radius 4\n";
        let tool = tool();
        with(&format!("{MAP}{lamp}{lamp}"), |open| {
            tool.shared.borrow_mut().select([10], open);
        });
        // Such as in Properties.
        with(&format!("{MAP}light at 5 1 5 radius 3\n{lamp}"), |open| {
            assert_eq!(tool.selected(open), Some(10));
        });
    }

    #[test]
    fn clicks_reach_marks_first_and_then_what_is_under_them() {
        with(MAP, |open| {
            let mut tool = tool();
            let mut click = |at| {
                assert_eq!(drag(&mut tool, open, at, at), [] as [serde_json::Value; 0]);
                tool.selected(open)
            };
            let lines = [5, 6, 3, 5].map(Some);
            assert_eq!([(); 4].map(|()| click(above(5.0, 1.005))), lines);
            assert_eq!(click(above(5.0, 1.1)), Some(3), "beside the mark");
            assert_eq!(click(above(5.0, 5.0)), Some(7), "the middle of an area");
            assert_eq!(click(above(5.5, 5.0)), Some(3), "inside of it");
            assert_eq!(click(above(5.5, 6.005)), Some(7), "its outline");
            // The next click there reaches what is under it, also in the 3D view.
            let edge = ray([5.5, 9.0, 3.0], [5.5, 6.0, 1.0]);
            assert_eq!([click(edge), click(edge)], [Some(3), Some(7)]);
            // An entity with shapes has no mark.
            assert_eq!(click(above(7.0, 7.0)), Some(9));
            // Also through a wall, but not behind the eye.
            assert_eq!(click(ray([1.0, 1.0, 1.5], [5.0, 1.0, 1.5])), Some(5));
            assert_eq!(click(ray([1.0, 1.0, 1.5], [-3.0, 1.0, 1.5])), None);
        });
    }

    /// A floor, two tables and a door that is one, too.
    const TABLES: &str = "isotope-map 1\nspawn at 9 9 0\n\
        box min -8 -8 -1 max 8 8 0 texture a\n\
        model table at 0 0 0 turn 90 # large\nmodel table at 4 0 0 solid none scale 0.5\n\
        entity door name gate\nmodel table at -4 0 0 entity gate\n";

    fn with_models<T>(text: &str, act: impl FnOnce(&Open) -> T) -> T {
        with(text, |open| {
            let map = crate::aim::tests::with_tables(open.map.unwrap().clone());
            let map = Some(&map);
            act(&Open { map, ..*open })
        })
    }

    #[test]
    fn the_size_of_a_model_is_new_after_its_file_has_changed() {
        let mut tool = tool();
        let large = with_models(TABLES, |open| {
            select(&mut tool, open, &[(0.0, 0.0)]);
            tool.label(open).unwrap()
        });
        // The same map, but the file is gone.
        let none = with(TABLES, |open| tool.label(open).unwrap());
        assert_eq!(none.1, "Model table, line 4");
        assert_ne!(large.1, none.1);
    }

    #[test]
    fn a_model_is_selected_and_dragged_along_the_ground() {
        with_models(TABLES, |open| {
            let mut tool = tool();
            let eye = [0.0, -4.0, 5.0];
            let [from, to] = [[0.0, 0.0, 1.0], [2.0, 1.0, 1.0]].map(|to| ray(eye, to));
            assert_eq!(
                drag(&mut tool, open, from, from),
                [] as [serde_json::Value; 0]
            );
            assert_eq!(tool.selected(open), Some(4));
            // The box around it, which turns with it, and nothing else.
            let mut lines = Vec::new();
            tool.draw(open, &mut lines);
            assert_eq!(lines.len(), 12);
            // Without the arrows, which are in front of it.
            tool.key(Key::Letter('Q'), open, &mut Vec::new());
            let edits = drag(&mut tool, open, from, to);
            assert_eq!(
                edits[0]["insert"][0],
                "model table at 2 1 0 turn 90 # large"
            );
            // A click through the space below its top reaches what is behind.
            let low = ray([0.0, -4.0, 0.6], [0.0, 1.0, 0.0]);
            drag(&mut tool, open, low, low);
            assert_eq!(tool.selected(open), Some(3));
        });
    }

    #[test]
    fn a_second_click_on_a_model_of_an_entity_selects_all_of_that() {
        with_models(TABLES, |open| {
            let mut tool = tool();
            let mut click = || {
                drag(&mut tool, open, above(-4.5, 0.5), above(-4.5, 0.5));
                tool.selected(open)
            };
            assert_eq!([click(), click(), click()], [7, 6, 3].map(Some));
        });
    }

    #[test]
    fn a_model_scales_evenly_and_turns_alone_and_with_a_box() {
        with_models(TABLES, |open| {
            let mut tool = tool();
            let mut gizmo = |lines: &[usize], letter| {
                tool.select(lines, open);
                tool.key(Key::Letter(letter), open, &mut Vec::new());
                tool.gizmo(open).unwrap().0
            };
            for lines in [&[4][..], &[6], &[4, 5]] {
                assert_eq!(gizmo(lines, 'W').shown, [true; 3]);
                let turn = gizmo(lines, 'E');
                assert_eq!((turn.kind, turn.shown), (GizmoKind::Rotate, [true; 3]));
                let scale = gizmo(lines, 'R');
                assert_eq!((scale.kind, scale.shown), (GizmoKind::Scale, [false; 3]));
                assert!(scale.has_middle);
            }
            // The cube in the middle, and then all others that are selected.
            assert_eq!(gizmo(&[3, 4], 'E').shown, [true; 3]);
            assert!(gizmo(&[3, 4], 'R').has_middle);
        });
    }

    #[test]
    fn models_are_copied_deleted_and_given_to_an_entity() {
        with_models(TABLES, |open| {
            let mut tool = tool();
            tool.select(&[3, 4], open);
            let copy = tool.shared.borrow_mut().copy(open).unwrap();
            let after = apply(open, &copy);
            assert!(
                after.contains("\nmodel table at 16 0 0 turn 90\n"),
                "{after}"
            );
            tool.select(&[4, 5], open);
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            let after = apply(open, &requests[0]);
            assert_eq!(map_text::parse(after.as_bytes()).unwrap().models.len(), 1);
            let texts: Vec<_> = TABLES.lines().collect();
            let wanted = [(4, texts[3]), (5, texts[4])].into();
            let to = crate::owner::Owner::Old("gate");
            let given = tool.shared.borrow_mut().give(open, &wanted, &to).unwrap();
            let map = map_text::parse(apply(open, &given).as_bytes()).unwrap();
            assert!(map.models.iter().all(|model| model.mover == Some(0)));
        });
    }

    /// A pool with a bottom and a wall, and a ladder in front of the wall.
    const POOL: &str = "isotope-map 1\nspawn at 9 9 0\n\
        box min 0 0 -3 max 8 8 -2 texture a\nbox min 0 8 -2 max 8 9 4 texture a\n\
        water min 0 0 -2 max 8 8 0 texture a # deep\n\
        ladder min 3 7.5 -2 max 4 8 4 facing 90\n";

    #[test]
    fn clicks_reach_water_and_then_what_is_under_it() {
        with(POOL, |open| {
            let mut tool = tool();
            let mut click = |at| {
                assert_eq!(drag(&mut tool, open, at, at), [] as [serde_json::Value; 0]);
                tool.selected(open)
            };
            let down = ray([4.0, 1.0, 3.0], [4.0, 3.0, -2.0]);
            assert_eq!([(); 3].map(|()| click(down)), [5, 3, 5].map(Some));
            // From below, its surface is in front of the sky.
            let up = ray([4.0, 1.0, -1.0], [4.0, 2.0, 3.0]);
            assert_eq!(click(up), Some(5));
            // Its other sides can't be seen.
            let beside = ray([-3.0, 4.0, -1.0], [4.0, 4.0, -1.9]);
            assert_eq!(click(beside), Some(3));
            // From above, both are as large. The higher one comes first.
            assert_eq!(
                [(); 3].map(|()| click(above(1.0, 1.0))),
                [5, 3, 5].map(Some)
            );
        });
        // Where other water goes on above it, there is no surface.
        let deeper = POOL.replace("spawn", "water min 0 0 -1 max 8 8 1 texture a\nspawn");
        with(&deeper, |open| {
            let mut tool = tool();
            let down = ray([4.0, 1.0, 3.0], [4.0, 3.0, -2.0]);
            for line in [2, 4, 2] {
                drag(&mut tool, open, down, down);
                assert_eq!(tool.selected(open), Some(line));
            }
        });
    }

    #[test]
    fn clicks_reach_the_wall_before_the_ladder_in_front_of_it() {
        with(POOL, |open| {
            let mut tool = tool();
            let mut click = |at| {
                drag(&mut tool, open, at, at);
                tool.selected(open)
            };
            let eye = [3.5, 2.0, 2.0];
            let inside = ray(eye, [3.3, 7.5, 2.0]);
            assert_eq!([(); 3].map(|()| click(inside)), [4, 6, 4].map(Some));
            let (outline, middle) = (ray(eye, [3.0, 7.5, 2.0]), ray(eye, [3.5, 7.75, 1.0]));
            assert_eq!([click(outline), click(outline)], [Some(6), Some(4)]);
            assert_eq!([click(middle), click(middle)], [Some(6), Some(4)]);
            // From above it is the smallest, wherever the click is on it.
            assert_eq!(click(above(3.2, 7.7)), Some(6));
        });
    }

    #[test]
    fn clicks_on_the_mark_and_in_the_space_of_a_force_select_it() {
        let text = "isotope-map 1\nspawn at 9 9 0\nbox min 0 0 -1 max 8 8 0 texture a\n\
            force min 2 2 0 max 4 4 2 carry 1.5 0 0\n";
        with(text, |open| {
            let click = |at| {
                let mut tool = tool();
                drag(&mut tool, open, at, at);
                tool.selected(open)
            };
            let eye = [3.0, -3.0, 3.0];
            assert_eq!(click(ray(eye, [3.0, 3.0, 1.0])), Some(4));
            assert_eq!(click(ray(eye, [2.5, 2.0, 0.0])), Some(4));
            // The floor is in front of its space, and the mark is elsewhere.
            assert_eq!(click(ray(eye, [3.5, 3.0, 0.0])), Some(3));
            assert_eq!(click(above(2.5, 2.5)), Some(4));
        });
    }

    #[test]
    fn water_and_ladders_change_as_boxes_do() {
        with(POOL, |open| {
            let drag = |start, from, to| {
                let mut tool = tool();
                drag(&mut tool, open, start, start);
                let edits = drag(&mut tool, open, from, to);
                edits[0]["insert"][0].as_str().unwrap().to_owned()
            };
            let ladder = |from, to| drag(above(3.5, 7.75), from, to);
            assert_eq!(
                ladder(above(3.5, 7.75), above(4.5, 6.75)),
                "ladder min 4 6.5 -2 max 5 7 4 facing 90"
            );
            assert_eq!(
                ladder(above(3.0, 7.75), above(2.0, 7.75)),
                "ladder min 2 7.5 -2 max 4 8 4 facing 90"
            );
            // The corner of the surface.
            let eye = [4.0, 4.0, 5.0];
            let (middle, corner) = (ray(eye, [4.0, 4.0, 0.0]), ray(eye, [8.0, 0.0, 0.0]));
            assert_eq!(
                drag(middle, corner, ray(eye, [9.0, -1.0, 0.0])),
                "water min 0 -1 -2 max 9 8 0 texture a # deep"
            );
        });
    }

    #[test]
    fn water_and_ladders_are_copied_and_deleted_with_shapes() {
        let mut tool = tool();
        let copied = with(POOL, |open| {
            let down = ray([1.0, 1.0, 3.0], [1.0, 1.0, 0.0]);
            drag(&mut tool, open, down, down);
            assert_eq!(
                select(&mut tool, open, &[(3.5, 7.75), (4.0, 8.5)]),
                [4, 5, 6]
            );
            let request = tool.shared.borrow_mut().copy(open).unwrap();
            apply(open, &request)
        });
        let copy = "box min 8 8 -2 max 16 9 4 texture a\nwater min 8 0 -2 max 16 8 0 texture a\n\
            ladder min 11 7.5 -2 max 12 8 4 facing 90\n";
        assert_eq!(copied, POOL.to_owned() + copy);
        with(&copied, |open| {
            assert_eq!(select(&mut tool, open, &[]), [7, 8, 9]);
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            assert_eq!(apply(open, &requests[0]), POOL);
        });
        // The water stays without what switched it.
        let tap = POOL.replace(" # deep", " switch tap # deep") + "entity flow name tap\n";
        with(&tap, |open| {
            tool.shared.borrow_mut().selected.clear();
            let line = tap.lines().count();
            assert_eq!(
                open.map
                    .unwrap()
                    .volumes
                    .iter()
                    .filter(|v| v.switch.is_some())
                    .count(),
                1
            );
            tool.shared.borrow_mut().select([line], open);
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            assert_eq!(apply(open, &requests[0]), POOL);
        });
        // Water alone is as wide as it says.
        with(POOL, |open| {
            tool.shared.borrow_mut().select([5], open);
            let request = tool.shared.borrow_mut().copy(open).unwrap();
            assert_eq!(
                request.input["edits"][0]["insert"][0],
                "water min 8 0 -2 max 16 8 0 texture a"
            );
        });
    }

    #[test]
    fn a_mark_moves_by_whole_steps_in_its_line() {
        with(MAP, |open| {
            let drag = |from, to| drag(&mut tool(), open, from, to);
            let moved =
                |line: usize, text: &str| json!({ "line": line, "remove": 1, "insert": [text] });
            let light = drag(above(5.0, 1.0), above(6.1, 0.4));
            assert_eq!(light, [moved(5, "light at 6 0.5 1.5 radius 4 # lamp")]);
            let area = drag(above(5.0, 5.0), above(4.0, 5.0));
            let there = "entity trigger min \"3 4 0\" max \"5 6 1\"";
            assert_eq!(area, [moved(7, there)]);
            let eye = [5.5, 9.0, 3.0];
            let by_its_edge = drag(ray(eye, [5.5, 6.0, 1.0]), ray(eye, [4.5, 6.0, 1.0]));
            assert_eq!(by_its_edge, [moved(7, there)]);
            // Along the ground from above, and upright from the side.
            let eye = [1.0, 0.0, 2.0];
            let start = drag(ray(eye, [1.0, 1.0, 0.0]), ray(eye, [0.0, 2.0, 0.0]));
            assert_eq!(start, [moved(2, "spawn at 0 2 0")]);
            let eye = [5.0, -3.0, 1.5];
            let light = drag(ray(eye, [5.0, 1.0, 1.5]), ray(eye, [4.0, 1.0, 2.0]));
            assert_eq!(light, [moved(5, "light at 4 1 2 radius 4 # lamp")]);
        });
    }

    #[test]
    fn a_mark_stays_selected_while_others_change_the_map() {
        let mut tool = tool();
        with(MAP, |open| {
            drag(&mut tool, open, above(1.0, 1.0), above(1.0, 1.0))
        });
        let later = MAP.replace("spawn", "# where players start\nspawn");
        with(&later, |open| {
            assert_eq!(tool.selected(open), Some(3));
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            assert_eq!(
                requests[0].input["edits"],
                json!([{ "line": 3, "remove": 1 }])
            );
            assert_eq!(tool.selected(open), None);
        });
    }

    #[test]
    fn a_lamp_stays_selected_when_it_changes_and_then_the_lines_around_it() {
        let mut tool = tool();
        with(MAP, |open| {
            drag(&mut tool, open, above(5.0, 1.0), above(5.0, 1.0));
            assert_eq!(tool.selected(open), Some(5));
        });
        let brighter = MAP.replace("radius 4 # lamp", "radius 4 brightness 3 # lamp");
        with(&brighter, |open| assert_eq!(tool.selected(open), Some(5)));
        let longer = brighter.replace("spawn", "sun direction 0 1 -1\nspawn");
        with(&longer, |open| {
            assert_eq!(tool.selected(open), Some(6));
            let moved = drag(&mut tool, open, above(5.0, 1.0), above(6.0, 1.0));
            assert_eq!(
                moved[0]["insert"][0],
                "light at 6 1 1.5 radius 4 brightness 3 # lamp"
            );
        });
        let shorter = brighter.replace("spawn at 1 1 0\n", "") + "spawn at 1 1 0\n";
        with(&shorter, |open| assert_eq!(tool.selected(open), None));
    }

    /// The first lamp points at the floor, away from where it is.
    fn spotlight() -> String {
        MAP.replace(
            "radius 4 # lamp",
            "radius 4  toward 6.5 3 0  cone 40 # lamp",
        )
    }

    #[test]
    fn a_spotlight_turns_to_where_its_handle_is_dragged() {
        with(&spotlight(), |open| {
            let turned = |place: &str| {
                let text = format!("light at 5 1 1.5 radius 4  toward {place}  cone 40 # lamp");
                vec![json!({ "line": 5, "remove": 1, "insert": [text] })]
            };
            let mut tool = tool();
            // Before the light is selected, there is no handle.
            drag(&mut tool, open, above(6.5, 3.0), above(6.5, 3.0));
            assert_eq!(tool.selected(open), Some(3));
            select(&mut tool, open, &[(6.5, 3.0), (5.0, 1.0)]);
            let mut drag = |from, to| {
                let edits = drag(&mut tool, open, from, to);
                assert_eq!(tool.selected(open), Some(5));
                edits
            };
            assert_eq!(drag(above(6.5, 3.0), above(7.1, 3.9)), turned("7 4 0"));
            // At a side of the wall, exactly on its surface.
            let eye = [5.0, 5.0, 2.0];
            let to_wall = drag(ray(eye, [6.5, 3.0, 0.0]), ray(eye, [3.0, 2.1, 1.4]));
            assert_eq!(to_wall, turned("3 2 1.5"));
            // Into the sky.
            let to_sky = drag(ray(eye, [6.5, 3.0, 0.0]), ray(eye, [6.0, 5.0, 9.0]));
            assert_eq!(to_sky, [] as [serde_json::Value; 0]);
        });
    }

    #[test]
    fn a_click_on_the_handle_selects_what_is_there() {
        with(&spotlight(), |open| {
            let mut tool = tool();
            select(&mut tool, open, &[(5.0, 1.0)]);
            drag(&mut tool, open, above(6.5, 3.0), above(6.5, 3.0));
            assert_eq!(tool.selected(open), Some(3));
        });
    }

    #[test]
    fn a_handle_under_the_mark_of_its_light_leaves_the_mouse_to_that() {
        let text = MAP.replace("4 # lamp", "4 toward 5 1 0 # lamp");
        with(&text, |open| {
            let mut tool = tool();
            select(&mut tool, open, &[(5.0, 1.0)]);
            let moved = drag(&mut tool, open, above(5.0, 1.0), above(6.0, 1.0));
            let expected = "light at 6 1 1.5 radius 4 toward 5 1 0 # lamp";
            assert_eq!(moved[0]["insert"][0], expected);
        });
    }

    #[test]
    fn a_light_says_what_it_will_be_while_it_is_dragged() {
        with(&spotlight(), |open| {
            let mut tool = tool();
            select(&mut tool, open, &[(5.0, 1.0)]);
            for (from, to, expected) in [
                ((6.5, 3.0), (7.0, 4.0), "at 5 1 1.5 radius 4  toward 7 4 0"),
                (
                    (5.0, 1.0),
                    (6.0, 1.0),
                    "at 6 1 1.5 radius 4  toward 6.5 3 0",
                ),
            ] {
                let mut act = |action, (x, y)| {
                    let mouse = Mouse {
                        action,
                        at: above(x, y),
                        reach: 0.01,
                        has_shift: false,
                    };
                    tool.mouse(&mouse, open, &mut Vec::new());
                    tool.dragged_light(open)
                };
                assert_eq!(act(Action::Press, from), None);
                let text = format!("light {expected}  cone 40 # lamp");
                assert_eq!(act(Action::Drag, to), Some((5, text)));
                assert_eq!(act(Action::Release, to), None);
            }
        });
    }

    #[test]
    fn a_line_that_took_the_place_of_a_deleted_one_is_not_selected() {
        let mut tool = tool();
        with(MAP, |open| {
            drag(&mut tool, open, above(2.5, 5.0), above(2.5, 5.0));
            assert_eq!(tool.selected(open), Some(4));
        });
        let wall = "box min 2 0 0 max 3 8 4 texture a\n";
        let later = MAP.replace(wall, "") + "spawn at 2 2 0\n";
        with(&later, |open| {
            assert_eq!(tool.selected(open), None);
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            assert!(requests.is_empty());
        });
    }

    #[test]
    fn what_changed_in_its_place_stays_selected() {
        let mut tool = tool();
        let moved = with(MAP, |open| {
            assert_eq!(select(&mut tool, open, &[(2.5, 5.0), (5.0, 5.0)]), [4, 7]);
            let requests = drag_with(&mut tool, open, false, above(5.0, 5.0), above(6.0, 5.0));
            apply(open, &requests[0])
        });
        for text in [&moved, MAP, &MAP.replace("max 3 8 4", "max 3 8 3")] {
            with(text, |open| {
                assert_eq!(select(&mut tool, open, &[]), [4, 7])
            });
        }
    }

    #[test]
    fn shift_adds_and_removes_and_a_click_leaves_one() {
        with(MAP, |open| {
            let mut tool = tool();
            // The light, the wall, the area and the door.
            let places = [(5.0, 1.0), (2.5, 5.0), (5.0, 5.0), (6.5, 7.5)];
            assert_eq!(select(&mut tool, open, &places), [4, 5, 7, 9]);
            assert_eq!(select(&mut tool, open, &[(2.5, 5.0)]), [5, 7, 9]);
            assert_eq!(select(&mut tool, open, &[(30.0, 30.0)]), [5, 7, 9]);
            assert!(drag(&mut tool, open, above(5.0, 5.0), above(5.0, 5.0)).is_empty());
            assert_eq!(select(&mut tool, open, &[]), [7]);
            select(&mut tool, open, &places[..1]);
            drag(&mut tool, open, above(30.0, 30.0), above(30.0, 30.0));
            assert!(select(&mut tool, open, &[]).is_empty());
        });
    }

    #[test]
    fn shapes_with_the_same_texture_join_the_selection() {
        let text = MAP.replace("8 4 texture a", "8 4 texture b on +x a")
            + "sphere min 0 0 5 max 1 1 6 texture b # a\n";
        with(&text, |open| {
            let mut tool = tool();
            // The lamp stays, though it has no texture.
            select(&mut tool, open, &[(5.0, 1.0), (6.5, 7.5)]);
            tool.shared.borrow_mut().add_same_texture(open);
            assert_eq!(select(&mut tool, open, &[]), [3, 5, 9]);
            assert_eq!(tool.selected(open), Some(9), "still the last one");
            for at in [above(30.0, 30.0), above(2.5, 5.0)] {
                drag(&mut tool, open, at, at);
            }
            tool.shared.borrow_mut().add_same_texture(open);
            assert_eq!(select(&mut tool, open, &[]), [4, 10]);
        });
    }

    #[test]
    fn several_things_are_moved_copied_and_deleted_in_one_step() {
        let text = MAP.replace("light at 5 1 3 ", "light at 5 1 3 toward 5 5 0 ");
        let places = [(2.5, 5.0), (5.0, 1.005), (5.0, 5.0)];
        let selected = [4, 6, 7];
        let mut tool = tool();
        let moved = with(&text, |open| {
            // The first light is in front of the second.
            select(&mut tool, open, &places[..2]);
            select(&mut tool, open, &places[1..]);
            drag(&mut tool, open, above(5.0, 1.0), above(5.0, 1.0));
            drag(&mut tool, open, above(5.0, 1.0), above(5.0, 1.0));
            assert_eq!(select(&mut tool, open, &[]), [6], "the second light");
            assert_eq!(select(&mut tool, open, &[places[0], places[2]]), selected);
            // It holds the side of the wall, but nothing is resized.
            let requests = drag_with(&mut tool, open, false, above(2.99, 5.0), above(3.99, 5.0));
            assert_eq!(requests.len(), 1);
            apply(open, &requests[0])
        });
        let expected = text
            .replace("min 2 0 0 max 3 8 4", "min 3 0 0 max 4 8 4")
            .replace("at 5 1 3 toward 5 5 0", "at 6 1 3 toward 6 5 0")
            .replace("min \"4 4 0\" max \"6 6 1\"", "min \"5 4 0\" max \"7 6 1\"");
        assert_eq!(moved, expected);
        let copied = with(&moved, |open| {
            assert_eq!(select(&mut tool, open, &[]), selected);
            let request = tool.shared.borrow_mut().copy(open).unwrap();
            apply(open, &request)
        });
        // As wide as all of them, from 3 to 7.
        let copy = "box min 7 0 0 max 8 8 4 texture a\n\
            light at 10 1 3 toward 10 5 0 radius 4\n\
            entity trigger min \"9 4 0\" max \"11 6 1\"\n";
        let lines: Vec<_> = moved.split_inclusive('\n').collect();
        assert_eq!(copied, lines[..7].concat() + copy + &lines[7..].concat());
        with(&copied, |open| {
            assert_eq!(select(&mut tool, open, &[]), [8, 9, 10]);
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            assert_eq!(requests.len(), 1);
            assert_eq!(apply(open, &requests[0]), moved);
            assert!(select(&mut tool, open, &[]).is_empty());
        });
    }

    #[test]
    fn a_drag_of_several_ends_if_someone_changed_one_of_them() {
        let mut tool = tool();
        with(MAP, |open| {
            assert_eq!(select(&mut tool, open, &[(2.5, 5.0), (5.0, 5.0)]), [4, 7]);
            let reach = 0.01;
            for (action, at) in [
                (Action::Press, above(5.0, 5.0)),
                (Action::Drag, above(6.0, 5.0)),
            ] {
                let has_shift = false;
                let mouse = Mouse {
                    action,
                    at,
                    reach,
                    has_shift,
                };
                tool.mouse(&mouse, open, &mut Vec::new());
            }
        });
        let later = MAP.replace("max 3 8 4", "max 3 8 3");
        with(&later, |open| {
            let mut requests = Vec::new();
            let mouse = Mouse {
                action: Action::Release,
                at: above(6.0, 5.0),
                reach: 0.01,
                has_shift: false,
            };
            tool.mouse(&mouse, open, &mut requests);
            assert!(requests.is_empty());
        });
    }

    #[test]
    fn a_hidden_mark_is_not_in_the_way_in_the_3d_view() {
        struct Hidden;
        impl VisibleMarks for Hidden {
            fn shows(&self, _: &Mark) -> bool {
                false
            }
        }
        with(MAP, |open| {
            let map = open.map.unwrap();
            let mouse = |at| Mouse {
                action: Action::Press,
                at,
                reach: 0.05,
                has_shift: false,
            };
            let line = |at, visible| {
                let found = targets(map, &mouse(at), visible);
                found.first().map(|target| target.line)
            };
            let through = ray([5.0, -3.0, 1.5], [5.0, 1.0, 1.5]);
            assert_eq!(line(through, &()), Some(5));
            assert_ne!(line(through, &Hidden), Some(5));
            assert_eq!(line(above(5.0, 1.0), &Hidden), Some(5));
        });
        with(POOL, |open| {
            let at = ray([3.5, 2.0, 2.0], [3.5, 7.75, 1.0]);
            let mouse = Mouse {
                action: Action::Press,
                at,
                reach: 0.05,
                has_shift: false,
            };
            let found = targets(open.map.unwrap(), &mouse, &Hidden);
            let lines: Vec<_> = found.iter().map(|target| target.line).collect();
            assert_eq!(lines, [4]);
        });
    }

    fn act(tool: &mut SelectTool, open: &Open, action: Action, at: At) -> Vec<Request> {
        shifted(tool, open, action, at, false)
    }

    fn shifted(
        tool: &mut SelectTool,
        open: &Open,
        action: Action,
        at: At,
        has_shift: bool,
    ) -> Vec<Request> {
        let mut requests = Vec::new();
        let mouse = Mouse {
            action,
            at,
            reach: 0.01,
            has_shift,
        };
        tool.mouse(&mouse, open, &mut requests);
        requests
    }

    fn press_key(tool: &mut SelectTool, open: &Open, key: Key) -> bool {
        tool.key(key, open, &mut Vec::new())
    }

    fn with_line(line: usize) -> SelectTool {
        let mut tool = tool();
        with(MAP, |open| tool.select(&[line], open));
        tool
    }

    /// On the ring around Z of something here, seen from above.
    fn on_ring(x: f32, y: f32, degrees: f32) -> At {
        let (sin, cos) = degrees.to_radians().sin_cos();
        above(x + 0.18 * cos, y + 0.18 * sin)
    }

    #[test]
    fn an_arrow_moves_by_steps_of_the_grid_and_shift_turns_them_off() {
        with(MAP, |open| {
            let mut tool = with_line(4);
            let edits = drag(&mut tool, open, above(2.6, 4.0), above(3.8, 4.7));
            assert_eq!(edits[0]["insert"][0], "box min 3 0 0 max 4 8 4 texture a");
            let mut tool = with_line(4);
            act(&mut tool, open, Action::Press, above(2.6, 4.0));
            let to = above(3.8, 4.7);
            shifted(&mut tool, open, Action::Drag, to, true);
            let (at, label) = tool.label(open).unwrap();
            assert_eq!((at.y, label.as_str()), (4.0, "1.2 0 0 m"));
            let mut lines = Vec::new();
            tool.draw(open, &mut lines);
            let right = lines.iter().map(|line| line.ends[0].x).fold(0.0, f32::max);
            assert!((right - 4.2).abs() < 1e-4, "{right}");
            let requests = act(&mut tool, open, Action::Release, to);
            let moved = apply(open, &requests[0]);
            assert!(moved.contains("box min 3.2 0 0 max 4.2 8 4 texture a\n"));
        });
    }

    #[test]
    fn a_ring_turns_by_steps_of_the_angle() {
        with(MAP, |open| {
            let mut tool = with_line(4);
            assert!(press_key(&mut tool, open, Key::Letter('E')));
            let edits = drag(
                &mut tool,
                open,
                on_ring(2.5, 4.0, 0.0),
                on_ring(2.5, 4.0, 40.0),
            );
            assert_eq!(
                edits[0]["insert"][0],
                "box min 2 0 0 max 3 8 4 texture a  turn 45"
            );
        });
        // An area has no angle.
        with(MAP, |open| {
            let mut tool = with_line(7);
            press_key(&mut tool, open, Key::Letter('E'));
            assert!(tool.next_step(open).contains("only turns by 90 degrees"));
            let to = on_ring(5.0, 5.0, 40.0);
            assert!(drag(&mut tool, open, on_ring(5.0, 5.0, 0.0), to).is_empty());
        });
    }

    #[test]
    fn several_things_turn_around_their_middle() {
        with(MAP, |open| {
            let mut tool = tool();
            tool.select(&[5, 6, 2], open);
            press_key(&mut tool, open, Key::Letter('E'));
            // They are between 1 and 5 along X.
            let requests = drag_with(
                &mut tool,
                open,
                false,
                on_ring(3.0, 1.0, 0.0),
                on_ring(3.0, 1.0, 92.0),
            );
            let turned = apply(open, &requests[0]);
            assert!(turned.contains("spawn at 3 -1 0  facing 90\n"), "{turned}");
            assert!(turned.contains("light at 3 3 1.5 radius 4 # lamp\n"));
            assert!(turned.contains("light at 3 3 3 radius 4\n"));
            assert_eq!(tool.selection(open).len(), 3);
        });
    }

    #[test]
    fn a_cube_resizes_a_box_by_the_grid_and_a_light_by_tenths() {
        with(MAP, |open| {
            let mut tool = with_line(4);
            press_key(&mut tool, open, Key::Letter('R'));
            // An arrow of 18 centimetres longer is 100 % more. This is 1.4 metres.
            let edits = drag(&mut tool, open, above(2.6, 4.0), above(2.672, 4.0));
            assert_eq!(
                edits[0]["insert"][0],
                "box min 1.75 0 0 max 3.25 8 4 texture a"
            );
            let mut tool = with_line(5);
            press_key(&mut tool, open, Key::Letter('R'));
            act(&mut tool, open, Action::Press, above(5.0, 1.0));
            // Twice as large would be 18 centimetres.
            act(&mut tool, open, Action::Drag, above(5.0, 1.097));
            assert_eq!(tool.label(open).unwrap().1, "radius 6 m");
            let expected = "light at 5 1 1.5 radius 6 # lamp";
            assert_eq!(tool.dragged_light(open), Some((5, expected.into())));
        });
    }

    #[test]
    fn a_lamp_can_only_move_and_the_window_says_why() {
        with(MAP, |open| {
            let mut tool = with_line(5);
            press_key(&mut tool, open, Key::Letter('E'));
            let (gizmo, _) = tool.gizmo(open).unwrap();
            assert_eq!(gizmo.kind, GizmoKind::Move);
            assert!(tool.next_step(open).starts_with("The light on line 5"));
            tool.select(&[4], open);
            assert_eq!(tool.gizmo(open).unwrap().0.kind, GizmoKind::Rotate);
            press_key(&mut tool, open, Key::Letter('Q'));
            assert_eq!(tool.gizmo(open), None);
        });
    }

    #[test]
    fn a_turned_box_moves_along_its_own_axes() {
        let text = MAP.replace("8 4 texture a", "8 4 texture a turn 90");
        with(&text, |open| {
            let mut tool = tool();
            tool.select(&[4], open);
            assert!(press_key(&mut tool, open, Key::Letter('X')));
            let (gizmo, _) = tool.gizmo(open).unwrap();
            assert!(gizmo.axes[0].distance(Vec3::Y) < 1e-6);
            // Its own X is the Y of the map, and as long as before.
            press_key(&mut tool, open, Key::Letter('R'));
            let edits = drag(&mut tool, open, above(2.5, 4.1), above(2.5, 4.28));
            assert_eq!(
                edits[0]["insert"][0],
                "box min 1.5 0 0 max 3.5 8 4 texture a turn 90"
            );
        });
    }

    #[test]
    fn escape_cancels_every_drag_and_nothing_else() {
        with(MAP, |open| {
            // The arrow, the middle and an edge.
            for from in [above(2.6, 4.0), above(2.5, 4.0), above(3.0, 6.0)] {
                let mut tool = with_line(4);
                assert!(!press_key(&mut tool, open, Key::Escape));
                act(&mut tool, open, Action::Press, from);
                act(&mut tool, open, Action::Drag, above(6.0, 4.0));
                assert!(press_key(&mut tool, open, Key::Escape));
                assert!(!press_key(&mut tool, open, Key::Escape));
                act(&mut tool, open, Action::Drag, above(7.0, 4.0));
                assert!(act(&mut tool, open, Action::Release, above(7.0, 4.0)).is_empty());
                assert_eq!(tool.selected(open), Some(4));
            }
        });
    }

    #[test]
    fn a_click_on_the_gizmo_reaches_what_is_under_it() {
        with(MAP, |open| {
            let mut tool = with_line(4);
            let arrow = above(2.6, 4.0);
            assert!(drag(&mut tool, open, arrow, arrow).is_empty());
            assert_eq!(tool.selected(open), Some(3));
            // Beside everything, it changes nothing.
            tool.select(&[2], open);
            let outside = MAP.replace("spawn at 1 1 0", "spawn at 20 20 0");
            with(&outside, |open| {
                tool.select(&[2], open);
                let arrow = above(20.1, 20.0);
                assert!(drag(&mut tool, open, arrow, arrow).is_empty());
                assert_eq!(tool.selected(open), Some(2));
            });
        });
    }

    #[test]
    fn what_is_not_possible_says_why_and_changes_nothing() {
        with(MAP, |open| {
            let mut tool = with_line(4);
            act(&mut tool, open, Action::Press, above(2.6, 4.0));
            act(&mut tool, open, Action::Drag, above(1200.0, 4.0));
            assert!(tool.next_step(open).contains("further than 1000 m"));
            assert!(act(&mut tool, open, Action::Release, above(1200.0, 4.0)).is_empty());
            assert!(tool.next_step(open).contains("further than 1000 m"));
            tool.select(&[5], open);
            assert!(!tool.next_step(open).contains("1000 m"));
        });
    }

    #[test]
    fn a_second_click_selects_the_whole_entity_which_changes_together() {
        let text = format!("{MAP}box min 6 7 2 max 7 8 3 texture a entity gate\n");
        let mut tool = tool();
        let moved = with(&text, |open| {
            let door = above(6.2, 7.2);
            for line in [10, 8, 9, 3, 10, 8] {
                assert!(drag(&mut tool, open, door, door).is_empty());
                assert_eq!(tool.selected(open), Some(line));
            }
            assert_eq!(
                tool.label(open).unwrap().1,
                "Door gate, 1 x 1 x 3 m, line 8"
            );
            // By one of its shapes, beside the gizmo.
            let requests = drag_with(&mut tool, open, false, door, above(7.2, 7.2));
            assert_eq!(requests.len(), 1);
            apply(open, &requests[0])
        });
        let expected = text
            .replace("origin \"7 7 1\"", "origin \"8 7 1\"")
            .replace("min 6 7", "min 7 7")
            .replace("max 7 8", "max 8 8");
        assert_eq!(moved, expected);
        // It stays selected in the new version, also with a line more in front of it.
        with(&moved, |open| assert_eq!(tool.selection(open), [8]));
        let longer = moved.replace("spawn", "# a door\nspawn");
        with(&longer, |open| {
            assert_eq!(tool.selection(open), [9]);
            press_key(&mut tool, open, Key::Letter('E'));
            let to = on_ring(7.5, 7.5, 45.0);
            let requests = drag_with(&mut tool, open, false, on_ring(7.5, 7.5, 0.0), to);
            assert_eq!(requests[0].input["edits"].as_array().unwrap().len(), 3);
            let copy = tool.shared.borrow_mut().copy(open).unwrap();
            let copied = apply(open, &copy);
            assert!(copied.ends_with("entity gate-2\n"), "{copied}");
            with(&copied, |open| {
                assert_eq!(tool.selection(open), [12]);
                let mut requests = Vec::new();
                tool.delete(open, &mut requests);
                assert_eq!(apply(open, &requests[0]), longer);
            });
        });
    }

    #[test]
    fn a_drag_ends_if_someone_changed_a_shape_of_the_entity() {
        let mut tool = tool();
        with(MAP, |open| {
            tool.select(&[8], open);
            act(&mut tool, open, Action::Press, above(6.6, 7.5));
            act(&mut tool, open, Action::Drag, above(7.6, 7.5));
        });
        with(&MAP.replace("max 7 8 2", "max 7 8 3"), |open| {
            let at = above(7.6, 7.5);
            assert!(act(&mut tool, open, Action::Release, at).is_empty());
            assert_eq!(tool.next_step(open), CHANGED);
        });
    }
}
