// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel Entities: a list of everything in the map that is no plain shape, in sections
//! by type or as a tree of links. It also moves the camera to what is selected.
//! `entity_rows.rs` says what the rows are.

use super::acts::Act;
use super::entity_rows::{Item, Row, Source, Wanted, rows};
use super::*;
use crate::things::bounds_of_lights;
use map_api::PlacedModel;
use std::collections::HashMap;
use std::sync::Weak;
use ui_egui::Icon;
use ui_egui::egui::{
    Align2, Button, Color32, FontId, Rect, Role, TextStyle, TextWrapMode, Vec2, WidgetInfo,
    WidgetText, pos2, vec2,
};

/// Of a row.
const HEIGHT: f32 = 20.0;
const ICON: f32 = 14.0;
/// The width of a button beside the search.
const BUTTON: f32 = 24.0;
/// How much further right a row is than the one that it is in, up to some depth.
const STEP: f32 = 12.0;
const DEEPEST: usize = 8;
/// The height of the list of problems.
const PROBLEMS: f32 = 60.0;
const MAX_SEARCH: usize = 100;
/// The camera looks at a box that goes at least this far from its middle, in metres.
/// Otherwise it would end inside of a lamp, and could not look at a point at all.
pub const AROUND: f32 = 0.7;
const PLAYER_HEIGHT: f32 = 1.8;

#[derive(Default)]
pub struct EntityList {
    search: String,
    by_links: bool,
    /// Which rows people opened or closed, by their keys.
    open: HashMap<u64, bool>,
    /// The same while they search, when everything that was found is open at first.
    open_found: HashMap<u64, bool>,
    rows: Vec<Row>,
    /// The version of the map that `rows` are of. None if something else is new.
    rows_of: Option<Weak<Map>>,
    /// What was selected in the last frame, and its name.
    last: Option<(Item, String)>,
    /// What was selected last was chosen here, and not with the tool, which can still
    /// have something else.
    pub holds: bool,
}

impl EntityList {
    /// For another map of the project. What people closed stays so.
    pub fn leave_map(&mut self) {
        let open = std::mem::take(&mut self.open);
        let by_links = self.by_links;
        *self = Self {
            open,
            by_links,
            ..Self::default()
        };
    }

    fn overrides(&mut self) -> &mut HashMap<u64, bool> {
        match self.search.trim().is_empty() {
            true => &mut self.open,
            false => &mut self.open_found,
        }
    }

    fn set_open(&mut self, key: u64, is_open: bool) {
        self.overrides().insert(key, is_open);
        self.rows_of = None;
    }

    fn build(&mut self, source: &Source) {
        let (search, by_links) = (self.search.clone(), self.by_links);
        let open = &*self.overrides();
        let is_open = &|key, first| open.get(&key).copied().unwrap_or(first);
        self.rows = rows(
            source,
            &Wanted {
                search: &search,
                by_links,
                is_open,
            },
        );
    }

    /// Opens whatever something is in.
    fn reveal(&mut self, source: &Source, item: Item) {
        let by_links = self.by_links;
        let wanted = Wanted {
            search: &self.search,
            by_links,
            is_open: &|_, first| first || !by_links,
        };
        let all = rows(source, &wanted);
        let Some(i) = all.iter().position(|row| row.item == Some(item)) else {
            return;
        };
        let mut depth = all[i].depth;
        for row in all[..i].iter().rev() {
            if row.depth < depth {
                depth = row.depth;
                self.set_open(row.key, true);
            }
        }
    }
}

/// What someone did with a row.
enum Click {
    Select,
    LookAt,
    Open(bool),
}

/// A small button with only an icon.
fn icon_button(icon: Icon, is_on: bool) -> Button<'static> {
    let icon = RichText::new(icon.letter()).font(Icon::font(ICON));
    Button::new(icon)
        .selected(is_on)
        .min_size(vec2(BUTTON, HEIGHT))
}

fn row(ui: &mut egui::Ui, i: usize, row: &Row, is_selected: bool) -> Option<Click> {
    let size = vec2(ui.available_width(), HEIGHT);
    let (_, place) = ui.allocate_space(size);
    let id = ui.scope_id().with(i);
    let response = ui.interact(place, id, Sense::click());
    let kind = Role::Button;
    response.widget_info(|| WidgetInfo::selected(kind, true, is_selected, &row.label));
    let mut hint = String::new();
    if let Some(problem) = &row.problem {
        hint = format!("{problem}\n\n");
    }
    let response = response.on_hover_text(hint + row.hint);
    if response.gained_focus() {
        // The arrow keys also go to rows that can't be seen yet.
        response.scroll_to_me(None);
    }
    let visuals = ui.style().interact_selectable(&response, is_selected);
    let is_section = row.item.is_none();
    let weak = ui.visuals().weak_text_color();
    let error = ui.visuals().error_fg_color;
    let painter = ui.painter();
    let fill = match is_section {
        _ if is_selected || response.hovered() || response.has_focus() => visuals.weak_bg_fill,
        true => ui
            .visuals()
            .widgets
            .noninteractive
            .bg_stroke
            .color
            .gamma_multiply(0.5),
        false => Color32::TRANSPARENT,
    };
    painter.rect(
        place,
        2.0,
        fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let icon = |icon: Icon, x: f32, color| {
        let at = pos2(x, place.center().y);
        let font = Icon::font(ICON);
        painter.text(at, Align2::CENTER_CENTER, icon.letter(), font, color);
    };

    let mut left = place.left() + 3.0 + STEP * row.depth.min(DEEPEST) as f32;
    let mut click = None;
    if let Some(is_open) = row.is_open {
        let arrow = match is_open {
            true => Icon::ChevronDown,
            false => Icon::ChevronRight,
        };
        let square = Rect::from_min_size(pos2(left - 3.0, place.top()), Vec2::splat(HEIGHT));
        let mut color = weak;
        if !is_section {
            let arrow = ui.interact(square, id.with("arrow"), Sense::click());
            let name = format!("Inside of {}", row.label);
            arrow.widget_info(|| WidgetInfo::selected(Role::Button, true, is_open, &name));
            let arrow = arrow.on_hover_text("Shows or hides what is inside");
            if arrow.hovered() || arrow.has_focus() {
                color = ui.visuals().strong_text_color();
            }
            if arrow.clicked() {
                click = Some(Click::Open(!is_open));
            }
        }
        icon(arrow, square.center().x, color);
    }
    left += HEIGHT - 5.0;
    if let Some(own) = row.icon {
        icon(own, left + ICON / 2.0, row.color);
        left += ICON + 5.0;
    }

    let mut right = place.right() - 10.0;
    if row.problem.is_some() {
        icon(Icon::Warning, right - ICON / 2.0, error);
        right -= ICON + 4.0;
    }
    if !row.note.is_empty() {
        let at = pos2(right, place.center().y);
        let font = FontId::proportional(TextStyle::Body.resolve(ui.style()).size - 2.0);
        let note = painter.text(at, Align2::RIGHT_CENTER, &row.note, font, weak);
        right = note.left() - 6.0;
    }
    let color = match row.is_faint && !is_selected {
        true => weak,
        false => visuals.text_color(),
    };
    let mut name = RichText::new(&row.name);
    if is_section {
        name = name.strong();
    }
    let wrap = Some(TextWrapMode::Truncate);
    let width = (right - left).max(0.0);
    let name = WidgetText::from(name).into_galley(ui, wrap, width, TextStyle::Body);
    let at = pos2(left, place.center().y - name.size().y / 2.0);
    ui.painter().galley(at, name, color);

    click.or(match row.is_open {
        Some(is_open) if is_section && response.clicked() => Some(Click::Open(!is_open)),
        _ if is_section => None,
        _ if response.double_clicked() => Some(Click::LookAt),
        _ => response.clicked().then_some(Click::Select),
    })
}

/// Of an entity with its shapes, or else its lights, if the map gives it a place.
fn bounds_of(map: &Map, entity: usize) -> Option<Bounds> {
    let mover = map.movers.iter().position(|mover| mover.entity == entity);
    mover
        .and_then(|mover| map.mover_bounds(mover))
        .or_else(|| bounds_of_lights(map, entity))
        .or_else(|| place(&map.entities[entity]))
}

/// Of what a line makes, if that has a place.
pub fn bounds_on(map: &Map, line: usize) -> Option<Bounds> {
    let is_it = |other: Option<usize>| other == Some(line);
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    let shapes = map.brushes.iter().chain(moving);
    let shapes = shapes.filter(|brush| is_it(brush.line)).map(|b| b.bounds());
    let volumes = map.volumes.iter().filter(|volume| is_it(volume.line));
    let volumes = volumes.map(|volume| (volume.min, volume.max));
    let lights = map.lights.iter().filter(|light| is_it(light.line));
    let lights = lights.map(|light| (light.position, light.position));
    let starts = map.spawns.iter().filter(|start| is_it(start.line));
    let starts = starts.map(|start| {
        let feet = start.position;
        (feet, feet + Vec3::Z * PLAYER_HEIGHT)
    });
    let models = map.models.iter().filter(|model| is_it(model.line));
    let models = models.map(PlacedModel::bounds);
    let paths = editor_api::marks(map).into_iter();
    let paths = paths.filter(|m| is_it(m.line) && matches!(m.thing, Thing::Path(_)));
    let all = shapes.chain(volumes).chain(lights);
    let all = all.chain(paths.map(|mark| mark.bounds));
    let all = all.chain(starts).chain(models);
    let entity = || map.entities.iter().position(|entity| is_it(entity.line));
    all.reduce(union).or_else(|| bounds_of(map, entity()?))
}

pub fn union((a, b): Bounds, (min, max): Bounds) -> Bounds {
    (a.min(min), b.max(max))
}

/// Makes it go at least so far from its middle.
pub fn at_least((min, max): Bounds, around: f32) -> Bounds {
    let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0);
    let half = half.max(Vec3::splat(around));
    (middle - half, middle + half)
}

impl Shown {
    pub(super) fn entities(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let Some(map) = self.map.clone() else {
            return;
        };
        self.problems(ui, &map);
        self.controls(ui, asks);
        let selected = self.selected();
        let is_new = self.follow_rows(&map, selected);
        let shape = self.entity.zip(self.line).filter(|(entity, line)| {
            map.entities[*entity].line != Some(*line) && entity_on(&map, *line) == Some(*entity)
        });
        let shape = shape.map(|(entity, line)| Item::Shape { entity, line });
        let mut clicked = None;
        let list = ScrollArea::vertical().auto_shrink([false; 2]);
        // However little the problems leave for it.
        let list = list.min_scrolled_height(0.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let all = &self.list.rows;
        list.show_rows(ui, HEIGHT, all.len(), |ui, seen| {
            let (top, first) = (ui.cursor().top(), seen.start);
            for i in seen {
                let item = all[i].item;
                let is_selected = item.is_some() && [selected, shape].contains(&item);
                let click = row(ui, i, &all[i], is_selected);
                clicked = click.map(|click| (i, click)).or(clicked.take());
            }
            let wanted = all.iter().position(|row| row.item == selected);
            if is_new && let Some(i) = wanted.filter(|_| selected.is_some()) {
                let top = top + (i as f32 - first as f32) * HEIGHT;
                let place =
                    Rect::from_min_size(pos2(ui.min_rect().left(), top), Vec2::splat(HEIGHT));
                let at_once = egui::style::ScrollAnimation::none();
                ui.scroll_to_rect_animation(place, None, at_once);
                ui.ctx().request_repaint();
            }
        });
        let Some((i, click)) = clicked else {
            return;
        };
        let Row { key, item, .. } = self.list.rows[i];
        ui.ctx().request_repaint();
        match (click, item) {
            (Click::Open(is_open), _) => self.list.set_open(key, is_open),
            // Another click puts it away.
            (Click::Select, Some(Item::Shape { entity, .. })) if shape == item => {
                self.choose(Item::Entity(entity), &map);
            }
            // Unless it was one of several. Then it is the only one that stays.
            (Click::Select, Some(_))
                if selected == item && shape.is_none() && self.selected_lines().len() < 2 =>
            {
                self.choose_nothing();
            }
            (Click::Select, Some(item)) => self.choose(item, &map),
            (Click::LookAt, Some(item)) => {
                self.choose(item, &map);
                asks.extend(self.place_of_selected().ok().map(Ask::LookAt));
            }
            (_, None) => {}
        }
    }

    /// The search, and the buttons beside it.
    fn controls(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().button_padding.x = 4.0;
            let width = ui.available_width() - 3.0 * (BUTTON + 3.0) - 8.0;
            let field = TextEdit::singleline(&mut self.list.search)
                .hint_text("Search entities")
                .char_limit(MAX_SEARCH)
                .desired_width(width.max(HEIGHT));
            let field = ui.add(field).on_hover_text(
                "Shows only what has these words in its name or its type. Escape shows \
                 everything again.",
            );
            let is_cancelled = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
            if is_cancelled {
                self.list.search.clear();
            }
            if field.changed() || is_cancelled {
                self.list.open_found.clear();
                self.list.rows_of = None;
            }
            for (by_links, icon, name, hint) in [
                (
                    false,
                    Icon::List,
                    "By type",
                    "By type: one section for each type",
                ),
                (
                    true,
                    Icon::Tree,
                    "By links",
                    "By links: under each entity, those that it starts or names",
                ),
            ] {
                let is_on = self.list.by_links == by_links;
                let button = ui.add(icon_button(icon, is_on)).on_hover_text(hint);
                button.widget_info(|| WidgetInfo::selected(Role::Button, true, is_on, name));
                if button.clicked() && !is_on {
                    self.list.by_links = by_links;
                    // What is selected should be seen there too.
                    (self.list.rows_of, self.list.last) = (None, None);
                }
            }
            let focus = self.focus();
            let (name, is_enabled) = (focus.name, focus.refusal.is_none());
            let button = focus.show(ui, icon_button(Icon::Focus, false), asks);
            button.widget_info(|| WidgetInfo::labeled(Role::Button, is_enabled, name));
        });
    }

    fn focus(&self) -> Act<'static> {
        let hint =
            "Moves the camera to what is selected. A double click in the list does the same.";
        let place = self.place_of_selected();
        let ask = Ask::LookAt(place.unwrap_or_default());
        Act {
            shortcut: "F",
            refusal: place.err(),
            ..Act::new("Look at what is selected", hint, ask)
        }
    }

    /// Where the camera should look, or why there is no such place.
    pub(super) fn place_of_selected(&self) -> Result<Bounds, &'static str> {
        const NOTHING: &str = "Select something first: here, or in a view of the map";
        let map = self.map.as_ref().ok_or(NOTHING)?;
        if self.lights.world.is_some() {
            return Err("The light of the world has no place in the map. It is everywhere.");
        }
        let found = match self.entity {
            Some(i) => {
                let own = self.line.filter(|line| entity_on(map, *line) == Some(i));
                own.and_then(|line| bounds_on(map, line))
                    .or_else(|| bounds_of(map, i))
                    .ok_or("The map gives this entity no place, so there is nothing to look at")?
            }
            None => (self.line.and_then(|line| bounds_on(map, line))).ok_or(NOTHING)?,
        };
        Ok(at_least(found, AROUND))
    }

    /// What of the list is selected, here or anywhere else in the window.
    fn selected(&self) -> Option<Item> {
        if let Some(kind) = self.lights.world {
            return Some(Item::World(kind));
        }
        if let Some(i) = self.entity {
            return Some(Item::Entity(i));
        }
        let (map, line) = (self.map.as_ref()?, self.line);
        line?;
        let light = map.lights.iter().position(|light| light.line == line);
        let start = || map.spawns.iter().position(|start| start.line == line);
        let model = || map.models.iter().position(|model| model.line == line);
        let found = light.map(Item::Light).or_else(|| start().map(Item::Spawn));
        let path = || map.paths.iter().position(|path| path.line == line);
        let found = found.or_else(|| model().map(Item::Model));
        found.or_else(|| path().map(Item::Path))
    }

    fn choose(&mut self, item: Item, map: &Map) {
        (self.list.holds, self.shows_owner) = (true, false);
        self.selection.clear();
        (self.entity, self.line, self.lights.world) = match item {
            Item::Entity(i) => (Some(i), map.entities[i].line, None),
            Item::Shape { entity, line } => (Some(entity), Some(line), None),
            Item::Light(i) => (None, map.lights[i].line, None),
            Item::Spawn(i) => (None, map.spawns[i].line, None),
            Item::Model(i) => (None, map.models[i].line, None),
            Item::Path(i) => (None, map.paths[i].line, None),
            Item::World(kind) => (None, None, Some(kind)),
        };
        if let Item::World(kind) = item {
            self.add_world_light(kind);
        }
        // Whoever clicks here sees it already.
        self.list.last = self.selected().map(|item| (item, self.name_of(item, map)));
    }

    /// For another panel, so the list then shows where it is.
    pub(super) fn choose_entity(&mut self, entity: usize) {
        let map = self.map.clone();
        if let Some(map) = map.filter(|map| entity < map.entities.len()) {
            self.choose(Item::Entity(entity), &map);
            self.list.last = None;
        }
    }

    fn choose_nothing(&mut self) {
        self.list.holds = true;
        self.selection.clear();
        (self.entity, self.line, self.lights.world) = (None, None, None);
    }

    fn name_of(&self, item: Item, map: &Map) -> String {
        match item {
            Item::Entity(i) => title(&map.entities[i]),
            _ => format!("{item:?}"),
        }
    }

    /// Makes the rows again if something is new. Returns whether something else is
    /// selected now, which the list then has to show.
    fn follow_rows(&mut self, map: &Arc<Map>, selected: Option<Item>) -> bool {
        let is_same_map = |rows_of: &Weak<Map>| std::ptr::eq(rows_of.as_ptr(), Arc::as_ptr(map));
        let is_other_map = !self.list.rows_of.as_ref().is_some_and(is_same_map);
        let now = selected.map(|item| (item, self.name_of(item, map)));
        let is_new = match (&self.list.last, &now) {
            (_, None) => false,
            // Its place in the map can change by itself.
            (Some((_, old)), Some((_, new))) if is_other_map => old != new,
            (old, new) => old != new,
        };
        let source = Source {
            map,
            known: &self.known,
            text: &self.map_text,
        };
        if let Some(item) = selected.filter(|_| is_new) {
            self.list.reveal(&source, item);
        }
        if is_other_map || self.list.rows_of.is_none() {
            self.list.build(&source);
            self.list.rows_of = Some(Arc::downgrade(map));
        }
        self.list.last = now;
        is_new
    }

    /// What is wrong with the entities, below their list. The rows say it too, unless they
    /// are closed or far away.
    fn problems(&mut self, ui: &mut egui::Ui, map: &Map) {
        let count = self.known.problem_count;
        if count == 0 {
            return;
        }
        let mut clicked = None;
        Panel::bottom("problems").show(ui, |ui| {
            // Closed at first, because it takes room from a small list.
            let part = ui.collapsing(format!("Problems: {count}"), |ui| {
                let list = ScrollArea::vertical().max_height(PROBLEMS);
                list.show(ui, |ui| {
                    for (entity, problem) in &self.known.problems {
                        let text = format!("{}: {problem}", title(&map.entities[*entity]));
                        let is_open = self.entity == Some(*entity);
                        let hint = format!("{text}\n\nClick to select the entity");
                        let line = ui.add(Button::selectable(is_open, text).truncate());
                        if line.on_hover_text(hint).clicked() {
                            clicked = Some(*entity);
                        }
                    }
                });
            });
            let hint = "Shows what is wrong with the entities. A red triangle marks them in the \
                        list.";
            part.header_response.on_hover_text(hint);
        });
        if let Some(entity) = clicked {
            self.choose_entity(entity);
        }
    }
}
