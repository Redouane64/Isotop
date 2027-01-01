// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players see of a file, such as a menu, beside or below its text.

use editor_api::egui::{ComboBox, Image, Panel, Ui};
use editor_api::{FilePicture, Open, PictureOf};

/// Of screens that people can see a picture for.
const SIZES: [[u32; 2]; 4] = [[1280, 720], [1920, 1080], [1024, 768], [720, 1280]];
/// From this width on, the picture is beside the text.
const WIDE: f32 = 640.0;
/// How much the picture gets at first.
const SHARE: f32 = 0.45;
/// Of the picture and of the text.
const MIN_SIZE: f32 = 150.0;

#[derive(Default)]
pub(crate) struct Picture {
    /// Which of `SIZES` it has.
    size: usize,
    language: Option<String>,
}

impl Picture {
    /// For another project.
    pub fn forget_language(&mut self) {
        self.language = None;
    }

    /// Nothing for files that have none.
    pub fn show(&mut self, ui: &mut Ui, open: &Open, file: &str) {
        let wanted = PictureOf {
            file: file.into(),
            size: SIZES[self.size],
            language: self.language.clone(),
        };
        if let FilePicture::None = open.files.picture(&wanted) {
            return;
        }
        let space = ui.available_size();
        let panel = match space.x >= WIDE {
            true => Panel::right("picture of a file").default_size(space.x * SHARE),
            false => Panel::bottom("picture below a file").default_size(space.y * SHARE),
        };
        let panel = panel.resizable(true).min_size(MIN_SIZE);
        let most = if space.x >= WIDE { space.x } else { space.y } - MIN_SIZE;
        panel
            .max_size(most.max(MIN_SIZE))
            .show(ui, |ui| self.draw(ui, open, wanted));
    }

    fn draw(&mut self, ui: &mut Ui, open: &Open, mut wanted: PictureOf) {
        let files = open.files.list().unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            let title = |[width, height]: [u32; 2]| format!("{width} x {height}");
            let sizes = ComboBox::from_id_salt("size").selected_text(title(wanted.size));
            let sizes = sizes.show_ui(ui, |ui| {
                for (i, size) in SIZES.into_iter().enumerate() {
                    ui.selectable_value(&mut self.size, i, title(size))
                        .on_hover_text("Shows it on a screen of this size, in pixels");
                }
            });
            sizes.response.on_hover_text("The size of the screen");
            let languages = files.iter().filter_map(|file| {
                let name = file.name.strip_prefix("texts/")?;
                name.strip_suffix(".toml")
            });
            let mut languages = languages.peekable();
            if languages.peek().is_none() {
                return;
            }
            const WRITTEN: &str = "As written";
            let shown = self.language.as_deref().unwrap_or(WRITTEN).to_owned();
            let choice = ComboBox::from_id_salt("language").selected_text(shown);
            let choice = choice.show_ui(ui, |ui| {
                ui.selectable_value(&mut self.language, None, WRITTEN)
                    .on_hover_text("Shows its texts without a translation");
                for language in languages {
                    ui.selectable_value(&mut self.language, Some(language.into()), language)
                        .on_hover_text("Shows its texts in this language");
                }
            });
            choice.response.on_hover_text("The language of the texts");
        });
        (wanted.size, wanted.language) = (SIZES[self.size], self.language.clone());
        match open.files.picture(&wanted) {
            FilePicture::None => {}
            FilePicture::Loading => drop(ui.weak("Drawing the picture")),
            FilePicture::Failed(why) => {
                ui.colored_label(ui.visuals().error_fg_color, why);
            }
            FilePicture::Ready(picture) => {
                let space = ui.available_size() / picture.size;
                let size = picture.size * space.min_elem().clamp(0.0, 1.0);
                ui.add(Image::from_texture(picture).fit_to_exact_size(size))
                    .on_hover_text("What players see, as it was saved last");
            }
        }
        // Otherwise the panel would become as small as the picture.
        ui.take_available_space();
    }
}
