// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! One model from all sides, with its animations, its hitboxes and its limits.

use editor_api::egui::{Align, ComboBox, Label, Layout, RichText, Sense, Ui, Vec2, vec2};
use editor_api::{
    MapModel, ModelLimits, ModelParts, ModelView, Open, Request, UNUSED, Weight, draw_picture,
    origin,
};
use serde_json::json;

/// As in the small pictures: from a bit to the side and above.
const FACING: f32 = 125.0;
const PITCH: f32 = -20.0;
/// Of the camera, for each point that the pointer moves.
const DEGREES: f32 = 0.5;
const ZOOM: (f32, f32) = (0.5, 20.0);
/// Of the picture.
const LEAST_HEIGHT: f32 = 120.0;
/// Of what is above and below the picture, as far as people should see it at once.
const REST: f32 = 110.0;

const SCROLL_BAR: f32 = 8.0;

pub struct Preview {
    /// `size` and `is_lighter` are those of each picture.
    view: ModelView,
}

impl Preview {
    pub fn new(model: &str) -> Self {
        Self {
            view: ModelView {
                model: model.into(),
                facing: FACING,
                pitch: PITCH,
                zoom: 1.0,
                animation: None,
                has_hitboxes: false,
                is_lighter: false,
                size: [1; 2],
            },
        }
    }

    pub fn model(&self) -> &str {
        &self.view.model
    }

    /// Shows this model. Another one starts afresh, but keeps the choice of hitboxes.
    pub fn follow(&mut self, model: &str) {
        if self.view.model != model {
            let has_hitboxes = self.view.has_hitboxes;
            *self = Self::new(model);
            self.view.has_hitboxes = has_hitboxes;
        }
    }

    /// Returns whether people close it. `height` is that of the place for it.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        open: &Open,
        model: &MapModel,
        height: f32,
        requests: &mut Vec<Request>,
    ) -> bool {
        // The bar for scrolling must not cover anything.
        ui.set_max_width(ui.available_width() - SCROLL_BAR);
        let is_closed = heading(ui, open, model);
        let library = open.library;
        // The details come with it.
        library.model_picture(&model.name);
        let details = library.model_details(&model.name);
        if let Some(problem) = details.and_then(|details| details.problem.as_ref()) {
            ui.colored_label(ui.visuals().error_fg_color, problem);
            return is_closed;
        }
        let limits = library.model_limits(&model.name);
        let lighter = limits.and_then(|limits| limits.lighter.as_ref());
        let most = (height - REST).max(LEAST_HEIGHT);
        match (limits, lighter) {
            (Some(limits), Some(Ok(lighter))) => {
                let both = [
                    ("As it is", &limits.now, false),
                    ("Lighter copy", lighter, true),
                ];
                ui.columns_const(|columns: &mut [Ui; 2]| {
                    for (column, (title, now, is_lighter)) in columns.iter_mut().zip(both) {
                        // Columns would stretch the lines.
                        column.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.strong(title);
                            self.picture(ui, open, most, is_lighter);
                            weight(ui, now, &limits.limit);
                        });
                    }
                });
                ui.label(format!(
                    "The copy was {}",
                    made_lighter(&limits.now, lighter)
                ));
                self.save(ui, open, model, requests);
            }
            _ => self.picture(ui, open, most, false),
        }
        self.motion(ui, library.model_parts(&model.name));
        if let Some(limits) = limits {
            if lighter.is_none_or(|lighter| lighter.is_err()) {
                weight(ui, &limits.now, &limits.limit);
            }
            if let Some(Err(why)) = lighter {
                let text = format!("There can't be a lighter copy: {why}");
                ui.colored_label(ui.visuals().error_fg_color, text);
            }
            about_type(ui, limits);
        }
        if let Some(details) = details {
            ui.label(details.size());
        }
        if let Some(parts) = library.model_parts(&model.name) {
            for (title, names) in [
                ("Materials", &parts.materials),
                ("Attachments", &parts.attachments),
            ] {
                if !names.is_empty() {
                    ui.label(format!("{title}: {}", names.join(", ")));
                }
            }
        }
        is_closed
    }

    /// As wide as the place, and at most as high as `most`.
    fn picture(&mut self, ui: &mut Ui, open: &Open, most: f32, is_lighter: bool) {
        let width = ui.available_width();
        let size = vec2(width, width.min(most));
        let (place, picture) = ui.allocate_exact_size(size, Sense::drag());
        let turned = picture.drag_delta() * DEGREES;
        let view = &mut self.view;
        // As if people held the side that they see.
        view.facing = (view.facing - turned.x).rem_euclid(360.0);
        view.pitch = (view.pitch - turned.y).clamp(-90.0, 90.0);
        if picture.hovered() {
            // Taken, so that the panel stays where it is.
            let wheel = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y));
            view.zoom = (view.zoom * (wheel * 0.005).exp()).clamp(ZOOM.0, ZOOM.1);
        }
        view.is_lighter = is_lighter;
        let pixels: Vec2 = size * ui.pixels_per_point();
        view.size = [pixels.x, pixels.y].map(|side| side.round().max(1.0) as u32);
        let library = open.library;
        let shown = library.model_view(view);
        ui.painter()
            .rect_filled(place, 2.0, ui.visuals().extreme_bg_color);
        if let Some(shown) = shown.or_else(|| library.model_picture(&view.model)) {
            draw_picture(ui, place, shown);
        }
        picture.on_hover_text("Drag to turn it. The mouse wheel moves closer or away.");
    }

    /// Chooses how it moves, and what else can be seen.
    fn motion(&mut self, ui: &mut Ui, parts: Option<&ModelParts>) {
        let view = &mut self.view;
        ui.horizontal_wrapped(|ui| {
            if let Some(parts) = parts {
                let has = |name: &String| parts.animations.iter().any(|(other, _)| other == name);
                // Its file can lose one.
                view.animation = view.animation.take().filter(has);
                if !parts.animations.is_empty() {
                    let shown = view.animation.clone();
                    let list = ComboBox::from_id_salt("animation")
                        .selected_text(shown.as_deref().unwrap_or(AT_REST))
                        .truncate();
                    let list = list.show_ui(ui, |ui| {
                        ui.selectable_value(&mut view.animation, None, AT_REST)
                            .on_hover_text("As it is in its file, without an animation");
                        for (name, seconds) in &parts.animations {
                            let choice = Some(name.clone());
                            ui.selectable_value(&mut view.animation, choice, name)
                                .on_hover_text(format!("Plays again and again, {seconds:.1} s"));
                        }
                    });
                    list.response
                        .on_hover_text("Which of its animations moves it");
                }
            }
            ui.checkbox(&mut view.has_hitboxes, "Hitboxes")
                .on_hover_text("Shows the boxes that shots can hit");
        });
    }

    fn save(&self, ui: &mut Ui, open: &Open, model: &MapModel, requests: &mut Vec<Request>) {
        let output = free_file(&model.file, open.library.models().unwrap_or_default());
        let button = ui.button("Save a lighter copy");
        let hint = format!("Makes {output}. The model itself stays as it is.");
        if button.on_hover_text(hint).clicked() {
            requests.push(Request {
                command: "reduce-model".into(),
                input: json!({
                    "folder": open.folder,
                    "model": model.file,
                    "output": format!("{}/{output}", open.folder),
                }),
            });
        }
    }
}

const AT_REST: &str = "At rest";

/// The name, with a button to close the preview. Returns whether people click that.
fn heading(ui: &mut Ui, open: &Open, model: &MapModel) -> bool {
    let is_unused = open
        .library
        .is_unused(editor_api::AssetKind::Model, &model.name);
    let is_closed = ui.horizontal(|ui| {
        let to_left = Layout::right_to_left(Align::Center);
        ui.with_layout(to_left, |ui| {
            let close = ui.small_button("Close");
            let is_closed = close.on_hover_text("Hides the preview").clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let name = Label::new(RichText::new(&model.name).strong()).truncate();
                ui.add(name)
                    .on_hover_text(origin(Some(&model.file), model.package.as_deref()));
            });
            is_closed
        })
        .inner
    });
    if is_unused {
        ui.weak("Unused").on_hover_text(UNUSED);
    }
    is_closed.inner
}

/// What it has of what it may have. More is in the colour of errors.
fn weight(ui: &mut Ui, now: &Weight, limit: &Weight) {
    let texture = [now.texture_size, limit.texture_size].map(|size| size as usize);
    for ([now, most], unit) in [
        ([now.triangles, limit.triangles], "triangles"),
        (texture, "pixels"),
        ([now.bones, limit.bones], "bones"),
    ] {
        // Many have no texture and no bones.
        if now == 0 {
            continue;
        }
        let text = RichText::new(format!("{now} of {most} {unit}"));
        ui.label(match now > most {
            true => text.color(ui.visuals().error_fg_color),
            false => text,
        })
        .on_hover_text(match unit {
            "pixels" => "Its largest texture, and the most that the settings allow",
            _ => "What it has, and the most that the settings allow",
        });
    }
}

fn about_type(ui: &mut Ui, limits: &ModelLimits) {
    let name = &limits.model_type;
    match limits.is_named {
        true => ui
            .label(format!("Type {name}"))
            .on_hover_text("As isotope.toml says under [model_types]"),
        false => ui.label(format!("Type {name}, assumed")).on_hover_text(
            "Its type decides how heavy it may be. Name it in isotope.toml, under [model_types].",
        ),
    };
    if let Some(before) = &limits.before {
        let mut text = made_lighter(before, &limits.now);
        text[..1].make_ascii_uppercase();
        ui.label(text)
            .on_hover_text("Isotope did this when it imported the Blender file.");
    }
}

/// What a lighter copy was made from, as far as it differs.
fn made_lighter(before: &Weight, after: &Weight) -> String {
    let triangles =
        (before.triangles != after.triangles).then(|| format!("{} triangles", before.triangles));
    let texture = (before.texture_size != after.texture_size)
        .then(|| format!("textures of {} pixels", before.texture_size));
    let from = Vec::from_iter(triangles.into_iter().chain(texture));
    format!("made lighter from {}", from.join(" and "))
}

/// Beside the model, with a name that no model has yet.
fn free_file(file: &str, models: &[MapModel]) -> String {
    let start = file.strip_suffix(".glb").unwrap_or(file);
    let is_taken = |file: &String| models.iter().any(|model| model.file == *file);
    let mut file = format!("{start}-light.glb");
    let mut number = 1;
    while is_taken(&file) {
        number += 1;
        file = format!("{start}-light-{number}.glb");
    }
    file
}
