// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How each row looks, and what its control does.

use super::numbers::{is_color, limits, step};
use super::{Held, REPEAT, REST, Row, Table, repaint_in};
use crate::choose::{What, chooser};
use crate::{Icon, Open};
use egui::collapsing_header::paint_default_icon;
use egui::text::CCursorRange;
use egui::{
    Align, Button, Checkbox, Color32, ComboBox, CursorIcon, Event, Id, Key, Label, Layout, Margin,
    Modifiers, MouseWheelUnit, PopupCloseBehavior, Rect, Response, RichText, Role as Kind,
    ScrollArea, Sense, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use world::{Meaning, Property, Role, Value};

const HEIGHT: f32 = 24.0;
const GAP: f32 = 4.0;
/// The column with the names gets this share of the width.
const NAMES: f32 = 0.36;
const NAME_WIDTH: [f32; 2] = [64.0, 170.0];
const RESET_WIDTH: f32 = 18.0;
/// Three numbers get a line of their own if they have less than this.
const VECTOR_WIDTH: f32 = 170.0;
const LETTER_WIDTH: f32 = 9.0;
const COLOR_WIDTH: f32 = 26.0;
/// One step for each click of the wheel, in pixels, and for each point of dragging.
const WHEEL: f64 = 1.0 / 50.0;
const DRAG: f64 = 0.25;
/// A longer list of names has a search, and one can only show so many.
const MANY: usize = 10;
const MOST: usize = 200;
const LIST_HEIGHT: f32 = 300.0;
/// Of the names below the search.
const FOUND_HEIGHT: f32 = 220.0;
const TOOLTIP_WIDTH: f32 = 300.0;
const MIXED: &str = "several";
/// The same in a field that is too small for the word.
const MIXED_NUMBER: &str = "...";

/// Like the lines of the axes in most programs for 3D.
const AXES: [(&str, Color32); 3] = [
    ("X", Color32::from_rgb(230, 90, 90)),
    ("Y", Color32::from_rgb(110, 190, 90)),
    ("Z", Color32::from_rgb(90, 140, 240)),
];
const COLORS: [(&str, Color32); 3] = [("R", AXES[0].1), ("G", AXES[1].1), ("B", AXES[2].1)];

impl Table {
    /// The title of a group. Returns whether its rows can be seen.
    pub(super) fn header(&mut self, ui: &mut Ui, id: &str, title: &str) -> bool {
        let (_, place) = ui.allocate_space(vec2(ui.available_width(), HEIGHT));
        let was_open = !self.closed.contains(title);
        // Tab goes from row to row, without a stop here.
        let header = ui.interact(place, Id::unique((id, title)), Sense::CLICK);
        let is_open = was_open != header.clicked();
        let hint = match is_open {
            true => "Click to hide these rows",
            false => "Click to show these rows",
        };
        let header = header.on_hover_text(hint);
        // There can also be a button with this title, such as Place in the tool bar.
        let called = format!("{title} rows");
        header
            .widget_info(|| WidgetInfo::selected(Kind::Button, ui.is_enabled(), is_open, &called));
        match is_open {
            true => self.closed.remove(title),
            false => self.closed.insert(title.into()),
        };
        let look = ui.style().interact(&header);
        ui.painter().rect_filled(place, 2.0, look.weak_bg_fill);
        let mut icon = header.clone();
        icon.rect = Rect::from_center_size(place.left_center() + vec2(11.0, 0.0), Vec2::splat(9.0));
        paint_default_icon(ui, if is_open { 1.0 } else { 0.0 }, &icon);
        let font = egui::TextStyle::Button.resolve(ui.style());
        let color = ui.visuals().strong_text_color();
        let text = ui
            .painter()
            .layout_no_wrap(title.to_owned(), font, color)
            .size();
        let at = pos2(place.left() + 22.0, place.center().y - text.y / 2.0);
        let clip = ui.painter().with_clip_rect(place);
        let font = egui::TextStyle::Button.resolve(ui.style());
        clip.text(at, egui::Align2::LEFT_TOP, title, font, color);
        is_open
    }

    /// Returns whether one of its fields has the focus.
    pub(super) fn row(&mut self, ui: &mut Ui, open: &Open, id: &str, row: &Row) -> bool {
        let property = row.property;
        let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
        let left = ui.cursor().left();
        let width = ui.available_width();
        let name_width = (width * NAMES).clamp(NAME_WIDTH[0], NAME_WIDTH[1]);
        let value_width = (width - name_width - RESET_WIDTH - 2.0 * GAP).max(40.0);

        let (_, line) = ui.allocate_space(vec2(width, HEIGHT));
        let at = |x: f32, width: f32| {
            Rect::from_min_size(pos2(left + x, line.top()), vec2(width, HEIGHT))
        };
        let is_vector = matches!(property.default, Value::Vector(_)) && !row.is_read_only;
        let is_tall = is_vector && !self.shows_automatic(row) && value_width < VECTOR_WIDTH;
        let (name, value) = match is_tall {
            false => (
                at(GAP, name_width - GAP),
                at(name_width + GAP, value_width - GAP),
            ),
            true => {
                let (_, below) = ui.allocate_space(vec2(width, HEIGHT));
                let whole = below.with_min_x(left + 2.0 * GAP);
                let whole = whole.with_max_x(line.right() - RESET_WIDTH - GAP);
                (at(GAP, width - RESET_WIDTH - 3.0 * GAP), whole)
            }
        };
        let reset = at(width - RESET_WIDTH - GAP / 2.0, RESET_WIDTH);
        let mut cell = |place: Rect, salt: &str| {
            let salt = (id, property.name.as_str(), salt);
            let layout = Layout::left_to_right(Align::Center);
            let place = UiBuilder::new().id_salt(salt).max_rect(place);
            let mut cell = ui.new_child(place.layout(layout));
            cell.spacing_mut().item_spacing.x = GAP;
            cell
        };

        self.name(&mut cell(name, "name"), row);
        let has_focus = self.value(&mut cell(value, "value"), open, id, row);
        if !row.is_read_only {
            self.back(&mut cell(reset, "back"), row);
        }

        let drafts = self.drafts.get(&property.name);
        let refused = drafts.and_then(|draft| draft.problem.as_ref());
        if let Some(problem) = refused.or(row.problem.as_ref()) {
            let text = RichText::new(problem).color(ui.visuals().error_fg_color);
            ui.indent((id, &property.name, "problem"), |ui| {
                ui.add(Label::new(text).wrap());
            });
            ui.add_space(3.0);
        }
        let color = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let line = egui::Stroke::new(1.0, color.gamma_multiply(0.6));
        let end = ui.cursor().top();
        ui.painter().hline(left..=left + width, end - 0.5, line);
        ui.spacing_mut().item_spacing.y = gap;
        has_focus
    }

    /// The first column. People can drag it if it is a number.
    fn name(&mut self, ui: &mut Ui, row: &Row) {
        let name = &row.property.name;
        let color = match self.is_set(row) {
            true => ui.visuals().strong_text_color(),
            false => ui.visuals().weak_text_color(),
        };
        let is_number = matches!(row.property.default, Value::Number(_)) && !row.is_read_only;
        let sense = if is_number { Sense::DRAG } else { Sense::HOVER };
        let label = Label::new(RichText::new(name).color(color)).selectable(false);
        let label = ui.add(
            label
                .truncate()
                .show_tooltip_when_elided(false)
                .sense(sense),
        );
        let how = match is_number {
            true => "Drag it to the left or right to change the number.",
            false => "",
        };
        let label = label.on_hover_ui(|ui| about(ui, row, how));
        if is_number {
            self.drag(ui, row, 0, label);
        }
    }

    fn drag(&mut self, ui: &Ui, row: &Row, part: usize, handle: Response) {
        let handle = handle.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        if handle.drag_started() {
            self.rest = 0.0;
        }
        if handle.dragged() {
            self.turn(ui, row, part, f64::from(handle.drag_delta().x) * DRAG);
        }
        if handle.drag_stopped() {
            self.rest = 0.0;
            if let Some(draft) = self.drafts.get_mut(&row.property.name) {
                draft.due = draft.due.map(|_| 0.0);
            }
        }
    }

    /// The last column.
    fn back(&mut self, ui: &mut Ui, row: &Row) {
        if row.is_required || (row.value.is_none() && !row.is_mixed) {
            return;
        }
        let icon = RichText::new(Icon::Undo.letter()).font(Icon::font(12.0));
        let button = Button::new(icon).frame_when_inactive(false).small();
        let hint = match (row.automatic, default_text(row.property)) {
            (Some(automatic), _) => format!("Take it away. Then: {}", sentence(automatic)),
            (None, Some(default)) => format!("Go back to the default: {default}"),
            _ => "Go back to the default".into(),
        };
        // Tab goes from row to row, without a stop here.
        let button = ui.add(button.sense(Sense::CLICK)).on_hover_text(hint);
        call(&button, row, "back");
        if button.clicked() {
            self.reset(ui, row);
        }
    }

    /// The control. Returns whether it has the focus.
    fn value(&mut self, ui: &mut Ui, open: &Open, id: &str, row: &Row) -> bool {
        let property = row.property;
        let parts = self.parts(row);
        if row.is_read_only {
            let text = match (row.is_mixed, &property.allows.unit) {
                (true, _) => MIXED.into(),
                (_, Some(unit)) => format!("{} {}", parts.join(" "), short(unit)),
                _ => parts.join(" "),
            };
            ui.add(Label::new(text).truncate())
                .on_hover_ui(|ui| about(ui, row, "You can't change it here."));
            return false;
        }
        let is_vector = matches!(property.default, Value::Vector(_));
        if let Some(automatic) = row
            .automatic()
            .filter(|_| is_vector && self.shows_automatic(row))
        {
            return self.begin(ui, row, automatic);
        }
        match (&property.default, property.role) {
            (_, Role::Links) => self.links(ui, row, &parts[0]),
            (Value::Entity(_), _) => self.reference(ui, row, &parts[0]),
            _ if property.allows.meaning == Some(Meaning::Path) => {
                self.reference(ui, row, &parts[0])
            }
            (Value::Bool(_), _) => self.tick(ui, row, &parts[0]),
            (Value::Number(_), _) => self.field(ui, id, row, (0, "value")),
            (Value::Vector(_), _) => self.vector(ui, id, row, &parts),
            (Value::Text(_), _) if !property.allows.choices.is_empty() => {
                self.choice(ui, row, &parts[0])
            }
            (Value::Text(_), _) if let Some(what) = What::of(property.allows.meaning) => {
                let mut name = parts[0].clone();
                let empty = match row.is_mixed {
                    true => MIXED,
                    false => row.automatic.unwrap_or("None"),
                };
                let look = (ui.available_width(), empty);
                let (button, is_new) = chooser(ui, "picture", open, what, &mut name, look);
                if is_new {
                    self.choose(ui, row, name);
                    button.request_focus();
                }
                self.see(&button, row, "value").0
            }
            (Value::Text(_), _) => self.field(ui, id, row, (0, "value")),
        }
    }

    /// Returns whether a control has the focus, and whether it is new there. It must then
    /// be in view, because Tab can go to one that isn't. `part` is what screen readers call
    /// it, after the name of the row.
    fn see(&mut self, control: &Response, row: &Row, part: &str) -> (bool, bool) {
        call(control, row, part);
        let has_focus = control.has_focus();
        let is_new = has_focus && self.focused != Some(control.id);
        if is_new {
            self.focused = Some(control.id);
            control.scroll_to_me(None);
        } else if !has_focus && self.focused == Some(control.id) {
            self.focused = None;
        }
        (has_focus, is_new)
    }

    fn tick(&mut self, ui: &mut Ui, row: &Row, text: &str) -> bool {
        let mut is_on = row.property.value(text) == Ok(Value::Bool(true));
        let is_unclear = row.is_mixed && text.is_empty();
        let tick = Checkbox::without_text(&mut is_on).indeterminate(is_unclear);
        let tick = ui
            .add(tick)
            .on_hover_ui(|ui| about(ui, row, "Click to change it."));
        if tick.changed() {
            self.choose(ui, row, is_on.to_string());
        }
        self.see(&tick, row, "value").0
    }

    /// Three empty fields would say nothing.
    fn begin(&mut self, ui: &mut Ui, row: &Row, automatic: &str) -> bool {
        let text = RichText::new(automatic).weak();
        let button = Button::new(text).truncate().frame_when_inactive(false);
        let how = "Click to choose something else.";
        let button = ui.add(button).on_hover_ui(|ui| about(ui, row, how));
        if button.clicked() {
            self.choose(ui, row, row.property.default.written());
        }
        self.see(&button, row, "value").0
    }

    fn shows_automatic(&self, row: &Row) -> bool {
        row.automatic().is_some() && !self.has_draft(row)
    }

    fn vector(&mut self, ui: &mut Ui, id: &str, row: &Row, parts: &[String]) -> bool {
        let is_color = is_color(row.property);
        let mut has_focus = false;
        if is_color {
            let number = |i: usize| {
                let number: Option<f64> = parts[i].trim().parse().ok();
                number.or(row.start(i)).unwrap_or_default().round() as u8
            };
            let mut rgb = [number(0), number(1), number(2)];
            ui.spacing_mut().interact_size.x = COLOR_WIDTH;
            let button = ui.color_edit_button_srgb(&mut rgb);
            let button = button.on_hover_ui(|ui| about(ui, row, "Click to choose a color."));
            if button.changed() {
                self.try_out(ui, row, rgb.map(|n| n.to_string()).into());
            }
            has_focus |= self.see(&button, row, "picker").0;
        }
        let width = (ui.available_width() - 2.0 * GAP) / 3.0;
        let axes = if is_color { &COLORS } else { &AXES };
        for (part, (letter, color)) in axes.iter().enumerate() {
            let size = vec2(width, HEIGHT);
            let layout = Layout::left_to_right(Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                let place = ui.allocate_space(vec2(LETTER_WIDTH, HEIGHT)).1;
                let text = RichText::new(*letter).color(*color).small();
                let label = Label::new(text).selectable(false).sense(Sense::DRAG);
                let how = "Drag it to the left or right to change this number.";
                let label = ui.put(place, label).on_hover_ui(|ui| about(ui, row, how));
                self.drag(ui, row, part, label);
                has_focus |= self.field(ui, id, row, (part, letter));
            });
        }
        has_focus
    }

    /// A field to write in, for a text or one number.
    fn field(&mut self, ui: &mut Ui, id: &str, row: &Row, (part, called): (usize, &str)) -> bool {
        let property = row.property;
        let id = Id::unique((id, "field", &property.name, part));
        let is_number = !matches!(property.default, Value::Text(_));
        let mut is_stepped = false;
        if ui.memory(|memory| memory.has_focus(id)) {
            if is_number {
                is_stepped = self.keys(ui, row, part);
                self.wheel(ui, id, row, part);
            }
        } else if self.focused == Some(id) {
            self.left(ui, row);
        }
        let is_done = ui.memory(|memory| memory.has_focus(id))
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));

        let mut parts = self.parts(row);
        let faint = (!self.is_set(row)).then(|| ui.visuals().weak_text_color());
        let hint = match row.is_mixed {
            true if matches!(property.default, Value::Vector(_)) => MIXED_NUMBER,
            true => MIXED,
            false => row.automatic.unwrap_or_default(),
        };
        let mut field = TextEdit::singleline(&mut parts[part])
            .id(id)
            .hint_text(RichText::new(hint).weak())
            .desired_width(f32::INFINITY)
            .text_color_opt(faint)
            .margin(Margin::symmetric(4, 2));
        let unit = property.allows.unit.as_deref();
        if let (Value::Number(_), Some(unit)) = (&property.default, unit) {
            field = field.suffix(RichText::new(short(unit)).weak());
        }
        let field = ui.add(field).on_hover_ui(|ui| {
            let by = step(property, row.value.unwrap_or_default());
            let how = match is_number {
                true => format!(
                    "Click it, then press Up or Down or turn the mouse wheel to change it by \
                     {by}. Shift makes that ten times as much, and Ctrl a tenth."
                ),
                false => "Enter writes it, and Escape takes back what you typed.".into(),
            };
            about(ui, row, &how);
        });
        if field.changed() {
            self.change(row, parts);
        }
        if is_done {
            self.write(ui, row);
        }
        let (has_focus, is_new) = self.see(&field, row, called);
        // So that the next letter replaces the text.
        if is_new || is_done || is_stepped {
            select_all(ui, id, &self.parts(row)[part]);
        }
        has_focus
    }

    /// Another place has the focus now.
    fn left(&mut self, ui: &Ui, row: &Row) {
        (self.held, self.rest) = (None, 0.0);
        if ui.input(|input| input.key_pressed(Key::Escape)) {
            self.cancel(row);
        } else if let Some(draft) = self.drafts.get_mut(&row.property.name) {
            draft.due = None;
        }
    }

    /// Up and Down change a number. The window says only once that a key is held, so this
    /// repeats it. Returns whether one of them is pressed.
    fn keys(&mut self, ui: &Ui, row: &Row, part: usize) -> bool {
        let mut presses = Vec::new();
        ui.input_mut(|input| {
            input.events.retain(|event| match event {
                Event::Key {
                    key: key @ (Key::ArrowUp | Key::ArrowDown),
                    pressed,
                    repeat,
                    modifiers,
                    ..
                } => {
                    if !repeat {
                        presses.push(Some((*key, *pressed, *modifiers)));
                    }
                    false
                }
                // Keys can be released without an event from now on.
                Event::PointerGone | Event::WindowFocused(false) => {
                    presses.push(None);
                    true
                }
                _ => true,
            });
        });
        let now = ui.input(|input| input.time);
        let way = |key: Key| if key == Key::ArrowUp { 1.0 } else { -1.0 };
        let has_pressed = !presses.is_empty();
        for press in presses {
            match press {
                Some((key, true, modifiers)) => {
                    let next = now + REST;
                    self.held = Some(Held { key, next });
                    self.step(ui, row, part, way(key) * super::factor(modifiers));
                }
                Some((key, false, _)) if self.held.as_ref().is_some_and(|h| h.key != key) => {}
                _ => self.held = None,
            }
        }
        let modifiers = ui.input(|input| input.modifiers);
        if let Some(held) = &mut self.held {
            let key = held.key;
            let is_due = now >= held.next;
            if is_due {
                held.next = now + REPEAT;
            }
            repaint_in(ui, held.next - now);
            if is_due {
                self.step(ui, row, part, way(key) * super::factor(modifiers));
            }
        }
        has_pressed
    }

    /// The wheel changes the number under the pointer, and nothing else moves.
    fn wheel(&mut self, ui: &Ui, id: Id, row: &Row, part: usize) {
        let is_over = ui
            .ctx()
            .read_response(id)
            .is_some_and(|field| field.contains_pointer());
        let scale = f64::from(ui.ctx().pixels_per_point());
        let (now, steps, has_turned) = ui.input(|input| {
            let steps = input.events.iter().filter_map(|event| match event {
                Event::MouseWheel { unit, delta, .. } => {
                    // Shift can turn it sideways.
                    let way = f64::from(delta.x + delta.y);
                    Some(match unit {
                        MouseWheelUnit::Point => way * scale * WHEEL,
                        _ => way,
                    })
                }
                _ => None,
            });
            let steps: Vec<f64> = steps.collect();
            (input.time, steps.iter().sum::<f64>(), !steps.is_empty())
        });
        // The panel can bring the field under the pointer while someone scrolls it.
        let is_scrolling = self.scrolled > 0.0 && now - self.scrolled < REST;
        if !is_over || is_scrolling {
            if has_turned {
                self.scrolled = now;
            }
            return;
        }
        ui.input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
        if has_turned {
            self.turn(ui, row, part, steps);
        }
    }

    fn choice(&mut self, ui: &mut Ui, row: &Row, text: &str) -> bool {
        let choices = &row.property.allows.choices;
        let title = |choice: &world::Choice| match (&*choice.name, &*choice.description) {
            ("", "") => "Default".to_owned(),
            ("", description) => description.to_owned(),
            (name, _) => name.to_owned(),
        };
        let is_unclear = row.is_mixed && text.is_empty() && !self.has_draft(row);
        let chosen = choices.iter().find(|choice| choice.name == text);
        let shown = match chosen {
            _ if is_unclear => MIXED.into(),
            Some(choice) => title(choice),
            None if text.is_empty() => row.automatic.unwrap_or_default().into(),
            None => text.into(),
        };
        let mut new = None;
        let list = list(ui, &shown, self.is_set(row)).show_ui(ui, |ui| {
            for choice in choices {
                let is_chosen = !is_unclear && choice.name == text;
                let line = ui.selectable_label(is_chosen, title(choice));
                let hint = match choice.description.is_empty() {
                    true => "Click to choose it",
                    false => &choice.description,
                };
                if line.on_hover_text(hint).clicked() {
                    new = Some(choice.name.clone());
                    ui.close();
                }
            }
        });
        let button = list.response.on_hover_ui(|ui| {
            let how = "Click to choose another one.";
            let description = chosen.map_or("", |choice| &choice.description);
            match description {
                "" => about(ui, row, how),
                now => about(ui, row, &format!("Now: {} {how}", sentence(now))),
            }
        });
        if let Some(new) = new {
            self.choose(ui, row, new);
            button.request_focus();
        }
        self.see(&button, row, "value").0
    }

    /// Those with their default stand back.
    fn is_set(&self, row: &Row) -> bool {
        row.value.is_some() || row.is_mixed || self.has_draft(row)
    }

    fn has_draft(&self, row: &Row) -> bool {
        let draft = self.drafts.get(&row.property.name);
        draft.is_some_and(|draft| !draft.parts.is_empty())
    }

    /// A list to tick any number of names.
    fn links(&mut self, ui: &mut Ui, row: &Row, text: &str) -> bool {
        let mut linked: Vec<&str> = text.split_whitespace().collect();
        let mut names = row.names.clone();
        // Links are separated by spaces.
        names.retain(|name| !name.contains(char::is_whitespace));
        // So that wrong ones can be removed.
        names.extend(&linked);
        let shown = match (linked.is_empty(), row.is_mixed && !self.has_draft(row)) {
            (_, true) => MIXED,
            (true, _) => "None",
            _ => text,
        };
        let mut is_new = false;
        let list = list(ui, shown, self.is_set(row)).show_ui(ui, |ui| {
            self.search(ui, names, |ui, name| {
                let mut is_linked = linked.contains(&name);
                let line = ui.checkbox(&mut is_linked, name);
                if line.on_hover_text("Tick it to link to this one").changed() {
                    is_new = true;
                    match is_linked {
                        true => linked.push(name),
                        false => linked.retain(|other| *other != name),
                    }
                }
            });
        });
        let how = "Click to choose what it links to.";
        let button = list.response.on_hover_ui(|ui| about(ui, row, how));
        self.opened(&button);
        if is_new {
            self.choose(ui, row, linked.join(" "));
        }
        self.see(&button, row, "value").0
    }

    /// A list to choose one name, or none.
    fn reference(&mut self, ui: &mut Ui, row: &Row, text: &str) -> bool {
        let is_unclear = row.is_mixed && !self.has_draft(row);
        let shown = match text {
            _ if is_unclear => MIXED,
            "" => row.automatic.unwrap_or("None"),
            name => name,
        };
        let mut new = None;
        let list = list(ui, shown, self.is_set(row)).show_ui(ui, |ui| {
            if !row.is_required {
                let none = ui.selectable_label(!is_unclear && text.is_empty(), "None");
                if none.on_hover_text("Click to refer to nothing").clicked() {
                    new = Some("");
                    ui.close();
                }
            }
            self.search(ui, row.names.clone(), |ui, name| {
                let line = ui.selectable_label(!is_unclear && name == text, name);
                if line.on_hover_text("Click to choose it").clicked() {
                    new = Some(name);
                    ui.close();
                }
            });
        });
        let how = "Click to choose another one.";
        let button = list.response.on_hover_ui(|ui| about(ui, row, how));
        self.opened(&button);
        if let Some(new) = new {
            self.choose(ui, row, new.into());
            button.request_focus();
        }
        self.see(&button, row, "value").0
    }

    fn opened(&mut self, button: &Response) {
        if button.clicked() {
            self.search.clear();
            self.is_search_new = true;
        }
    }

    /// Draws each name once, sorted. A long list gets a field to look for a few of them.
    fn search<'a>(
        &mut self,
        ui: &mut Ui,
        mut names: Vec<&'a str>,
        mut draw: impl FnMut(&mut Ui, &'a str),
    ) {
        names.retain(|name| !name.is_empty());
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            ui.weak("Nothing that fits has a name.");
        }
        if names.len() <= MANY {
            return names.into_iter().for_each(|name| draw(ui, name));
        }
        let field = TextEdit::singleline(&mut self.search).hint_text("Search");
        let field = ui.add(field.desired_width(180.0));
        let field = field.on_hover_text("Write a part of the name to find it");
        // While egui measures the list, nobody can write there.
        if self.is_search_new && !ui.is_sizing_pass() {
            self.is_search_new = false;
            field.request_focus();
        }
        let search = self.search.trim().to_lowercase();
        names.retain(|name| name.to_lowercase().contains(&search));
        // It keeps its height, or it would stay small after a search.
        let list = ScrollArea::vertical().max_height(FOUND_HEIGHT);
        let list = list.min_scrolled_height(FOUND_HEIGHT);
        list.auto_shrink([true, false]).show(ui, |ui| {
            if names.is_empty() {
                ui.weak("Nothing has this name.");
            }
            for name in names.iter().take(MOST) {
                draw(ui, name);
            }
            if names.len() > MOST {
                let all = names.len();
                ui.weak(format!("These are {MOST} of {all}. Search for the others."));
            }
        });
    }
}

/// For screen readers, and for tests: such as "speed: value" or "move: X".
fn call(control: &Response, row: &Row, part: &str) {
    let name = &row.property.name;
    control.ctx.accesskit_node_builder(control.id, |node| {
        node.set_label(format!("{name}: {part}"));
        // What stands in an empty field is not its name.
        if let Some(hint) = node.placeholder().map(String::from) {
            node.clear_placeholder();
            node.set_description(hint);
        }
    });
}

fn select_all(ui: &Ui, field: Id, text: &str) {
    let mut state = TextEdit::load_state(ui.ctx(), field).unwrap_or_default();
    let everything = CCursorRange::select_all_str(text);
    state.cursor.set_char_range(Some(everything));
    state.store(ui.ctx(), field);
}

/// Looks like a button, as wide as the column. It stays open for a search and for more
/// than one tick.
fn list<'a>(ui: &Ui, shown: &str, is_set: bool) -> ComboBox<'a> {
    let mut text = RichText::new(shown);
    if !is_set {
        text = text.weak();
    }
    ComboBox::from_id_salt("list")
        .selected_text(text)
        .width(ui.available_width())
        .height(LIST_HEIGHT)
        .truncate()
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
}

/// The tooltip: what a value means, what it can be, and how to change it.
fn about(ui: &mut Ui, row: &Row, how: &str) {
    ui.set_max_width(TOOLTIP_WIDTH);
    let property = row.property;
    ui.strong(&property.name);
    ui.label(facts(row).join(" "));
    if row.is_mixed {
        ui.label("What is selected doesn't agree. Changing it changes all of them.");
    }
    if !how.is_empty() {
        ui.weak(how);
    }
}

/// As sentences.
fn facts(row: &Row) -> Vec<String> {
    let property = row.property;
    let mut facts = Vec::new();
    let description = property.description.trim();
    if !description.is_empty() {
        facts.push(sentence(description));
    }
    let unit = property.allows.unit.as_deref();
    if is_color(property) {
        facts.push("Red, green and blue, each from 0 to 255.".into());
    } else {
        let end = unit.map_or_else(String::new, |unit| format!(" {unit}"));
        match limits(property) {
            [Some(min), Some(max)] => facts.push(format!("From {min} to {max}{end}.")),
            [Some(min), None] => facts.push(format!("{min}{end} or more.")),
            [None, Some(max)] => facts.push(format!("At most {max}{end}.")),
            [None, None] => facts.extend(unit.map(|unit| format!("Measured in {unit}."))),
        }
    }
    match row.automatic {
        Some(automatic) => facts.push(format!("Unless you change it: {}", sentence(automatic))),
        None => {
            let default = default_text(property).filter(|_| !row.is_required);
            facts.extend(default.map(|default| format!("Unless you change it, it is {default}.")));
        }
    }
    facts
}

/// With its unit. None if it is empty.
fn default_text(property: &Property) -> Option<String> {
    let text = property.default.written();
    let text = match (&property.default, text.as_str()) {
        (_, "") => return None,
        (Value::Bool(true), _) => "on".into(),
        (Value::Bool(false), _) => "off".into(),
        _ => text,
    };
    let unit = property.allows.unit.as_deref();
    Some(unit.map_or(text.clone(), |unit| format!("{text} {unit}")))
}

fn sentence(text: &str) -> String {
    // Maps are described with the names of their values in these.
    let text = text.trim().replace('`', "");
    match text.ends_with(['.', '!', '?']) {
        true => text,
        false => format!("{text}."),
    }
}

/// So that it fits into a field.
fn short(unit: &str) -> &str {
    if unit == "degrees" { "°" } else { unit }
}
