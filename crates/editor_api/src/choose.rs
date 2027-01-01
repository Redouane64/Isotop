// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Chooses a material or a model by its picture, the same way everywhere in the editor.

use crate::{AssetKind, Dragged, Library, MapMaterial, MapModel, Open};
use egui::{
    Align2, Color32, FontId, Label, Popup, PopupCloseBehavior, Rect, Response, RichText, Role,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextStyle, TextWrapMode, Ui, Vec2, WidgetInfo,
    WidgetText, load::SizedTexture, pos2, vec2,
};
use world::Meaning;

/// The side of the square that a picture in a list fits into.
const PICTURE: f32 = 64.0;
/// A picture with its name below it.
const CELL: Vec2 = vec2(76.0, 88.0);
/// The side of the square for the one that people point at.
const PREVIEW: f32 = 256.0;
const BUTTON_WIDTH: f32 = 200.0;
/// Of the list that a button opens.
const LIST: Vec2 = vec2(412.0, 360.0);

/// Of the unused, for whoever wants to delete them.
pub const UNUSED: &str =
    "Nothing in the project uses it. Scripts that put its name together are not noticed.";

/// What people choose from.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum What {
    Material,
    Model,
}

/// One of the list.
struct Listed<'a> {
    name: &'a str,
    /// `None` if it is the engine's own.
    file: Option<&'a str>,
    package: Option<&'a str>,
}

impl What {
    /// None for what has no pictures.
    pub(crate) fn of(meaning: Option<Meaning>) -> Option<Self> {
        match meaning? {
            Meaning::Material => Some(Self::Material),
            Meaning::Model => Some(Self::Model),
            _ => None,
        }
    }

    fn list(self, library: &dyn Library) -> Option<impl Iterator<Item = Listed<'_>>> {
        let (materials, models): (&[MapMaterial], &[MapModel]) = match self {
            Self::Material => (library.materials()?, &[]),
            Self::Model => (&[], library.models()?),
        };
        let materials = materials.iter().map(|material| Listed {
            name: &material.name,
            file: material.file.as_deref(),
            package: material.package.as_deref(),
        });
        let models = models.iter().map(|model| Listed {
            name: &model.name,
            file: Some(&model.file),
            package: model.package.as_deref(),
        });
        Some(materials.chain(models))
    }

    fn find<'a>(self, open: &Open<'a>, name: &str) -> Option<Listed<'a>> {
        self.list(open.library)?.find(|listed| listed.name == name)
    }

    /// Why there is no list.
    fn list_problem<'a>(self, open: &Open<'a>) -> Option<&'a str> {
        match self {
            Self::Material => open.library.problem(),
            Self::Model => open.library.models_problem(),
        }
    }

    fn picture(self, open: &Open, name: &str) -> Option<SizedTexture> {
        match self {
            Self::Material => open.library.picture(name),
            Self::Model => open.library.model_picture(name),
        }
    }

    fn preview(self, open: &Open, name: &str) -> Option<SizedTexture> {
        match self {
            Self::Material => open.library.preview(name),
            Self::Model => open.library.model_preview(name),
        }
    }

    /// What people can't see in the picture.
    fn about(self, open: &Open, name: &str) -> Option<String> {
        if self == Self::Material {
            let details = open.library.details(name)?;
            let [width, height] = details.size;
            let size = format!("{width} x {height} pixels");
            let special = details.special.iter().copied();
            let all: Vec<_> = std::iter::once(size.as_str()).chain(special).collect();
            return Some(all.join(", "));
        }
        let details = open.library.model_details(name)?;
        let (size, triangles) = (details.size(), details.triangles);
        Some(format!("{size}, {triangles} triangles"))
    }

    /// A word for what is wrong, and an explanation. None until it is known.
    fn problem(self, open: &Open, name: &str) -> Option<(&'static str, String)> {
        let mut list = self.list(open.library)?;
        if !list.any(|listed| listed.name == name) {
            let why = match self {
                Self::Material => "No material or texture has this name.",
                Self::Model => "No model has this name.",
            };
            return Some(("missing", why.into()));
        }
        let problem = match self {
            Self::Material => open.library.details(name)?.problem.clone()?,
            Self::Model => open.library.model_details(name)?.problem.clone()?,
        };
        Some(("broken", problem))
    }

    /// For a name that nothing has.
    fn without_file(self) -> &'static str {
        match self {
            Self::Material => {
                "Nothing has this name yet. It shows magenta squares until a file does."
            }
            Self::Model => "Nothing has this name yet. The map shows nothing until a file does.",
        }
    }
}

/// A button with the picture and the name of a material or texture, as `texture` in a map
/// takes it. It opens a list to choose another one, or to write a name that nothing has
/// yet. An empty name is shown as "None". Returns whether people chose one.
///
/// `id` tells it from others in the same place.
pub fn choose_material(ui: &mut Ui, id: &str, open: &Open, name: &mut String) -> bool {
    let look = (BUTTON_WIDTH, "None");
    chooser(ui, id, open, What::Material, name, look).1
}

/// The same for a model, as `model` in a map takes it.
pub fn choose_model(ui: &mut Ui, id: &str, open: &Open, name: &mut String) -> bool {
    let look = (BUTTON_WIDTH, "None");
    chooser(ui, id, open, What::Model, name, look).1
}

/// The same with another width, and another text instead of an empty name. Also returns
/// the button.
pub(crate) fn chooser(
    ui: &mut Ui,
    id: &str,
    open: &Open,
    what: What,
    name: &mut String,
    (width, empty): (f32, &str),
) -> (Response, bool) {
    let chosen = ui.push_id(id, |ui| {
        let button = button(ui, open, what, name, (width, empty));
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
            let picked = pick(ui, open, what, &mut search, name, (height, hint));
            let picked = picked.or_else(|| other_name(ui, open, what, search.trim()));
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

/// Pictures and names in rows, of which only those in view are drawn and asked for. For the
/// panel of assets: models can be dragged out of it, and it marks what is unused.
pub struct PictureGrid<'a> {
    pub kind: AssetKind,
    pub names: &'a [&'a str],
    pub chosen: &'a str,
    pub height: f32,
    /// What a click does.
    pub hint: &'a str,
    /// Scrolls to the one that is chosen.
    pub reveals: bool,
}

impl PictureGrid<'_> {
    /// Returns the name of the one that people click.
    pub fn show(&self, ui: &mut Ui, open: &Open) -> Option<String> {
        let what = match self.kind {
            AssetKind::Material => What::Material,
            AssetKind::Model => What::Model,
            AssetKind::Sound | AssetKind::Music => return None,
        };
        let chosen = self.names.iter().position(|name| *name == self.chosen);
        let start = chosen.filter(|_| self.reveals);
        let is_unused = |name: &str| open.library.is_unused(self.kind, name);
        let look = Look {
            what,
            chosen: self.chosen,
            hint: self.hint,
            is_unused: &is_unused,
            can_drag: what == What::Model,
            can_shrink: true,
        };
        grid(ui, open, self.names, &look, self.height, start)
    }
}

/// What the cells of a grid have in common.
struct Look<'a> {
    what: What,
    chosen: &'a str,
    hint: &'a str,
    is_unused: &'a dyn Fn(&str) -> bool,
    can_drag: bool,
    /// Leaves room below a few.
    can_shrink: bool,
}

/// The field to search with.
pub fn search_field(ui: &mut Ui, search: &mut String) {
    let field = TextEdit::singleline(search).hint_text("Search");
    let field = field.id(search_id(ui)).desired_width(f32::INFINITY);
    ui.add(field)
        .on_hover_text("Write a part of the name to find it");
}

/// A search with the pictures and names of everything that it finds, which fill `height`.
/// `hint` says what a click does. Returns the name of the one that people click.
fn pick(
    ui: &mut Ui,
    open: &Open,
    what: What,
    search: &mut String,
    chosen: &str,
    (height, hint): (f32, &str),
) -> Option<String> {
    let bottom = ui.cursor().top() + height;
    search_field(ui, search);
    if let Some(problem) = what.list_problem(open) {
        ui.colored_label(ui.visuals().error_fg_color, problem);
    }
    let Some(list) = what.list(open.library) else {
        // Otherwise a popup would stay as small as it is without the list.
        ui.allocate_space(vec2(ui.available_width(), bottom - ui.cursor().top()));
        return None;
    };
    let search = search.trim().to_lowercase();
    let is_found = |listed: &Listed| listed.name.to_lowercase().contains(&search);
    let found: Vec<_> = list.filter(is_found).map(|listed| listed.name).collect();
    if found.is_empty() {
        ui.weak("Nothing has this name.");
    }
    let look = Look {
        what,
        chosen,
        hint,
        is_unused: &|_| false,
        can_drag: false,
        can_shrink: false,
    };
    let height = bottom - ui.cursor().top();
    grid(ui, open, &found, &look, height, None)
}

/// `start` is the index of the name that comes into view. Without one, people scroll.
fn grid(
    ui: &mut Ui,
    open: &Open,
    names: &[&str],
    look: &Look,
    height: f32,
    start: Option<usize>,
) -> Option<String> {
    let gap = ui.spacing().item_spacing;
    let columns = ((ui.available_width() + gap.x) / (CELL.x + gap.x)).max(1.0) as usize;
    let mut list = ScrollArea::vertical()
        .max_height(height.max(CELL.y))
        .auto_shrink([false, look.can_shrink]);
    if let Some(start) = start {
        list = list.vertical_scroll_offset((start / columns) as f32 * (CELL.y + gap.y));
    }
    let mut clicked = None;
    list.show_rows(ui, CELL.y, names.len().div_ceil(columns), |ui, rows| {
        for row in rows {
            ui.horizontal(|ui| {
                for name in names.iter().skip(row * columns).take(columns) {
                    let cell = cell(ui, open, name, look);
                    if look.can_drag {
                        cell.dnd_set_drag_payload(Dragged::Model(String::from(*name)));
                    }
                    let is_unused = (look.is_unused)(name);
                    if cell
                        .on_hover_ui(|ui| {
                            preview(ui, open, look.what, name, look.hint);
                            if is_unused {
                                ui.weak(UNUSED);
                            }
                        })
                        .clicked()
                    {
                        clicked = Some(String::from(*name));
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
fn other_name(ui: &mut Ui, open: &Open, what: What, name: &str) -> Option<String> {
    // In a map, these would end the name.
    let is_allowed = |c: char| !c.is_whitespace() && !['#', '"'].contains(&c);
    if name.is_empty() || !name.chars().all(is_allowed) || what.find(open, name).is_some() {
        return None;
    }
    let button = ui.button(format!("Use the name \"{name}\" anyway"));
    let button = button.on_hover_text(what.without_file());
    button.clicked().then(|| name.into())
}

fn button(
    ui: &mut Ui,
    open: &Open,
    what: What,
    name: &str,
    (width, empty): (f32, &str),
) -> Response {
    let size = vec2(width, ui.spacing().interact_size.y);
    let (place, button) = ui.allocate_exact_size(size, Sense::click());
    let look = ui.style().interact(&button);
    ui.painter()
        .rect_filled(place, look.corner_radius, look.weak_bg_fill);
    let mut text = RichText::new(if name.is_empty() { empty } else { name });
    let square = Rect::from_min_size(place.min, Vec2::splat(size.y)).shrink(1.0);
    if !name.is_empty() {
        if let Some(picture) = what.picture(open, name) {
            draw_picture(ui, square, picture);
        }
        if let Some((word, _)) = what.problem(open, name) {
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
        _ => preview(ui, open, what, name, hint),
    })
}

fn cell(ui: &mut Ui, open: &Open, name: &str, look: &Look) -> Response {
    let what = look.what;
    let sense = match look.can_drag {
        true => Sense::click_and_drag(),
        false => Sense::click(),
    };
    let (place, cell) = ui.allocate_exact_size(CELL, sense);
    let colors = ui.style().interact_selectable(&cell, look.chosen == name);
    ui.painter().rect_filled(place, 2.0, colors.weak_bg_fill);
    let middle = place.center_top() + vec2(0.0, 4.0 + PICTURE / 2.0);
    let square = Rect::from_center_size(middle, Vec2::splat(PICTURE));
    if let Some(picture) = what.picture(open, name) {
        draw_picture(ui, square, picture);
    }
    if let Some((word, _)) = what.problem(open, name) {
        let (color, font) = (
            ui.visuals().error_fg_color,
            TextStyle::Small.resolve(ui.style()),
        );
        mark(ui, square, word, color, font);
    }
    let below = Rect::from_min_max(pos2(place.left(), square.bottom()), place.max);
    let text = RichText::new(name).small();
    let text = match (look.is_unused)(name) {
        true => text.weak().italics(),
        false => text.color(colors.text_color()),
    };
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

/// As large as fits into the place, in its middle.
pub fn draw_picture(ui: &Ui, place: Rect, picture: SizedTexture) {
    let scale = place.size() / picture.size.max(Vec2::splat(1.0));
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let at = Rect::from_center_size(place.center(), picture.size * scale.min_elem());
    ui.painter().image(picture.id, at, whole, Color32::WHITE);
}

/// Where something comes from, from its file and package.
pub fn origin(file: Option<&str>, package: Option<&str>) -> String {
    match (file, package) {
        (None, _) => "Part of the engine".into(),
        (Some(file), None) => file.into(),
        (Some(file), Some(package)) => format!("{file} in the package {package}"),
    }
}

/// What people see while they point at one.
fn preview(ui: &mut Ui, open: &Open, what: What, name: &str, hint: &str) {
    ui.set_max_width(PREVIEW);
    ui.strong(name);
    if let Some(picture) = what.preview(open, name) {
        let size = picture.size * (PREVIEW / picture.size.max_elem().max(1.0));
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        let whole = Rect::from_center_size(place.center(), Vec2::splat(PREVIEW));
        draw_picture(ui, whole, picture);
    }
    match (what.problem(open, name), what.about(open, name)) {
        (Some((_, problem)), _) => {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        (None, Some(about)) => {
            ui.label(about);
        }
        (None, None) => {}
    }
    if let Some(listed) = what.find(open, name) {
        ui.label(origin(listed.file, listed.package));
    }
    ui.weak(hint);
}
