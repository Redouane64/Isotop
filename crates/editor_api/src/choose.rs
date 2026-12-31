// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Chooses a material by its picture, the same way everywhere in the editor.

use crate::{MapMaterial, Open};
use egui::{
    Align2, Color32, FontId, Label, Popup, PopupCloseBehavior, Rect, Response, RichText, Role,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextStyle, TextWrapMode, Ui, Vec2, WidgetInfo,
    WidgetText, load::SizedTexture, pos2, vec2,
};

/// The side of the square that a picture in a list fits into.
const PICTURE: f32 = 64.0;
/// A picture with its name below it.
const CELL: Vec2 = vec2(76.0, 88.0);
/// The side of the square for the one that people point at.
const PREVIEW: f32 = 256.0;
const BUTTON_WIDTH: f32 = 200.0;
/// Of the list that a button opens.
const LIST: Vec2 = vec2(412.0, 360.0);

/// A button with the picture and the name of a material or texture, as `texture` in a map
/// takes it. It opens a list to choose another one, or to write a name that nothing has
/// yet. An empty name is shown as "None". Returns whether people chose one.
///
/// `id` tells it from others in the same place.
pub fn choose_material(ui: &mut Ui, id: &str, open: &Open, name: &mut String) -> bool {
    material_button(ui, id, open, name, (BUTTON_WIDTH, "None")).1
}

/// The same with another width, and another text instead of an empty name. Also returns
/// the button.
pub(crate) fn material_button(
    ui: &mut Ui,
    id: &str,
    open: &Open,
    name: &mut String,
    (width, empty): (f32, &str),
) -> (Response, bool) {
    let chosen = ui.push_id(id, |ui| {
        let button = button(ui, open, name, (width, empty));
        let written = button.id.with("search");
        let kept = ui.data(|data| data.get_temp(written)).unwrap_or_default();
        let (mut search, mut is_new): (String, bool) = match button.clicked() {
            true => (String::new(), true),
            false => kept,
        };
        let list = Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let list = list.show(|ui| {
            ui.set_width(LIST.x);
            // So that people can write at once. While egui measures the list, it can't.
            if is_new && !ui.is_sizing_pass() {
                is_new = false;
                ui.memory_mut(|memory| memory.request_focus(search_id(ui)));
            }
            let hint = "Click to choose it";
            // The button below it must also fit into a small window.
            let height = LIST.y.min(ui.ctx().content_rect().height() - 60.0);
            let picked = pick_material(ui, open, &mut search, name, height, hint);
            let picked = picked.or_else(|| other_name(ui, open, search.trim()));
            if picked.is_some() {
                ui.close();
            }
            picked
        });
        ui.data_mut(|data| data.insert_temp(written, (search, is_new)));
        (button, list.and_then(|list| list.inner))
    });
    let (button, chosen) = chosen.inner;
    let is_new = chosen.is_some();
    *name = chosen.unwrap_or_else(|| std::mem::take(name));
    (button, is_new)
}

/// The same as `choose_material`, for the models of the project.
pub fn choose_model(ui: &mut Ui, id: &str, open: &Open, name: &mut String) -> bool {
    // Its details come with it.
    open.library.model_picture(name);
    let field = TextEdit::singleline(name).hint_text("Name of a model");
    let field = field.id(ui.scope_id().with(id)).desired_width(BUTTON_WIDTH);
    let hint = "Such as chair for models/chair.glb";
    ui.add(field).on_hover_text(hint).changed()
}

/// A search with the pictures and names of everything that it finds, which fill `height`.
/// Only those in view are asked for. `hint` says what a click does. Returns the name of
/// the one that people click.
pub fn pick_material(
    ui: &mut Ui,
    open: &Open,
    search: &mut String,
    chosen: &str,
    height: f32,
    hint: &str,
) -> Option<String> {
    let bottom = ui.cursor().top() + height;
    let field = TextEdit::singleline(search).hint_text("Search");
    let field = field.id(search_id(ui)).desired_width(f32::INFINITY);
    ui.add(field)
        .on_hover_text("Write a part of the name to find it");
    if let Some(problem) = open.library.problem() {
        ui.colored_label(ui.visuals().error_fg_color, problem);
    }
    let Some(materials) = open.library.materials() else {
        // Otherwise a popup would stay as small as it is without the list.
        ui.allocate_space(vec2(ui.available_width(), bottom - ui.cursor().top()));
        return None;
    };
    let search = search.trim().to_lowercase();
    let is_found = |material: &&MapMaterial| material.name.to_lowercase().contains(&search);
    let found: Vec<_> = materials.iter().filter(is_found).collect();
    if found.is_empty() {
        ui.weak("Nothing has this name.");
    }
    let gap = ui.spacing().item_spacing.x;
    let columns = ((ui.available_width() + gap) / (CELL.x + gap)).max(1.0) as usize;
    let list = ScrollArea::vertical()
        .max_height((bottom - ui.cursor().top()).max(CELL.y))
        .auto_shrink([false; 2]);
    let mut clicked = None;
    list.show_rows(ui, CELL.y, found.len().div_ceil(columns), |ui, rows| {
        for row in rows {
            ui.horizontal(|ui| {
                for material in found.iter().skip(row * columns).take(columns) {
                    let cell = cell(ui, open, material, chosen);
                    if cell
                        .on_hover_ui(|ui| preview(ui, open, &material.name, hint))
                        .clicked()
                    {
                        clicked = Some(material.name.clone());
                    }
                }
            });
        }
    });
    clicked
}

fn search_id(ui: &Ui) -> egui::Id {
    ui.scope_id().with("search")
}

/// Offers what people wrote, if it is not in the list.
fn other_name(ui: &mut Ui, open: &Open, name: &str) -> Option<String> {
    // In a map, these would end the name.
    let is_allowed = |c: char| !c.is_whitespace() && !['#', '"'].contains(&c);
    if name.is_empty() || !name.chars().all(is_allowed) || find(open, name).is_some() {
        return None;
    }
    let button = ui.button(format!("Use the name \"{name}\" anyway"));
    let hint = "Nothing has this name yet. It shows magenta squares until a file does.";
    button.on_hover_text(hint).clicked().then(|| name.into())
}

fn button(ui: &mut Ui, open: &Open, name: &str, (width, empty): (f32, &str)) -> Response {
    let size = vec2(width, ui.spacing().interact_size.y);
    let (place, button) = ui.allocate_exact_size(size, Sense::click());
    let look = ui.style().interact(&button);
    ui.painter()
        .rect_filled(place, look.corner_radius, look.weak_bg_fill);
    let mut text = RichText::new(if name.is_empty() { empty } else { name });
    let square = Rect::from_min_size(place.min, Vec2::splat(size.y)).shrink(1.0);
    if !name.is_empty() {
        if let Some(picture) = open.library.picture(name) {
            draw_picture(ui, square, picture);
        }
        if let Some((word, _)) = problem(open, name) {
            text = RichText::new(format!("{name} ({word})")).color(ui.visuals().error_fg_color);
        }
    }
    let rest = Rect::from_min_max(pos2(square.right() + 4.0, place.top()), place.max);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text.text()));
    let wrap = Some(TextWrapMode::Truncate);
    let text = WidgetText::from(text).into_galley(ui, wrap, rest.width(), TextStyle::Body);
    let at = pos2(rest.left(), rest.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, look.text_color());
    let hint = "Click to choose another one by its picture";
    button.on_hover_ui(|ui| match name {
        "" => drop(ui.label(hint)),
        _ => preview(ui, open, name, hint),
    })
}

fn cell(ui: &mut Ui, open: &Open, material: &MapMaterial, chosen: &str) -> Response {
    let name = &material.name;
    let (place, cell) = ui.allocate_exact_size(CELL, Sense::click());
    let look = ui.style().interact_selectable(&cell, chosen == name);
    ui.painter().rect_filled(place, 2.0, look.weak_bg_fill);
    let middle = place.center_top() + vec2(0.0, 4.0 + PICTURE / 2.0);
    let square = Rect::from_center_size(middle, Vec2::splat(PICTURE));
    if let Some(picture) = open.library.picture(name) {
        draw_picture(ui, square, picture);
    }
    if let Some((word, _)) = problem(open, name) {
        let (color, font) = (
            ui.visuals().error_fg_color,
            TextStyle::Small.resolve(ui.style()),
        );
        mark(ui, square, word, color, font);
    }
    let below = Rect::from_min_max(pos2(place.left(), square.bottom()), place.max);
    let text = RichText::new(name).small().color(look.text_color());
    ui.put(
        below.shrink2(vec2(3.0, 0.0)),
        Label::new(text).truncate().selectable(false),
    );
    cell
}

/// A frame around a picture, and a word below its middle.
fn mark(ui: &Ui, square: Rect, word: &str, color: Color32, font: FontId) {
    let painter = ui.painter();
    let band = square.with_min_y(square.bottom() - 16.0);
    painter.rect_filled(band, 0.0, ui.visuals().extreme_bg_color);
    painter.text(band.center(), Align2::CENTER_CENTER, word, font, color);
    let line = Stroke::new(2.0, color);
    painter.rect_stroke(square, 0.0, line, StrokeKind::Inside);
}

/// As large as fits into the square.
fn draw_picture(ui: &Ui, square: Rect, picture: SizedTexture) {
    let size = picture.size * (square.width() / picture.size.max_elem().max(1.0));
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let at = Rect::from_center_size(square.center(), size);
    ui.painter().image(picture.id, at, whole, Color32::WHITE);
}

/// What people see while they point at one.
fn preview(ui: &mut Ui, open: &Open, name: &str, hint: &str) {
    ui.set_max_width(PREVIEW);
    ui.strong(name);
    if let Some(picture) = open.library.preview(name) {
        let size = picture.size * (PREVIEW / picture.size.max_elem().max(1.0));
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        let whole = Rect::from_center_size(place.center(), Vec2::splat(PREVIEW));
        draw_picture(ui, whole, picture);
    }
    match (problem(open, name), open.library.details(name)) {
        (Some((_, problem)), _) => {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        (None, Some(details)) => {
            let [width, height] = details.size;
            let size = format!("{width} x {height} pixels");
            let all: Vec<_> = std::iter::once(size.as_str())
                .chain(details.special.iter().copied())
                .collect();
            ui.label(all.join(", "));
        }
        (None, None) => {}
    }
    if let Some(material) = find(open, name) {
        ui.label(match (&material.file, &material.package) {
            (None, _) => "Part of the engine".into(),
            (Some(file), None) => file.clone(),
            (Some(file), Some(package)) => format!("{file} in the package {package}"),
        });
    }
    ui.weak(hint);
}

fn find<'a>(open: &Open<'a>, name: &str) -> Option<&'a MapMaterial> {
    let materials = open.library.materials()?;
    materials.iter().find(|material| material.name == name)
}

/// A word for what is wrong, and an explanation. None until it is known.
fn problem(open: &Open, name: &str) -> Option<(&'static str, String)> {
    open.library.materials()?;
    if find(open, name).is_none() {
        let why = "No material or texture has this name.";
        return Some(("missing", why.into()));
    }
    let problem = open.library.details(name)?.problem.clone()?;
    Some(("broken", problem))
}
