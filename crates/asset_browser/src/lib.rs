// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel of the editor that shows the materials, models, sounds and music of a project,
//! to choose, inspect and hear them. `docs/editor.md` explains it to people.

mod preview;
mod sounds;

use editor_api::egui::{Align, Label, Layout, RichText, ScrollArea, TextStyle, Ui, vec2};
use editor_api::{
    Asset, AssetKind, ChosenModel, ChosenTexture, MissingAsset, Open, Panel, Panels, PictureGrid,
    Request, UNUSED, search_field,
};
use modules::{Info, Module, RegisterError, Registry};
use preview::Preview;

/// From here on, things fit beside each other.
const WIDE: f32 = 500.0;
/// Of the preview beside the pictures.
const PREVIEW_WIDTH: (f32, f32) = (240.0, 460.0);
/// How much of the height the pictures keep above a preview.
const GRID_PART: f32 = 0.35;

const KINDS: [(AssetKind, &str, &str); 4] = [
    (
        AssetKind::Material,
        "Materials",
        "What the sides of shapes can show: materials, and textures without one",
    ),
    (
        AssetKind::Model,
        "Models",
        "What a map can place, such as a chair from Blender",
    ),
    (AssetKind::Sound, "Sounds", "Short sounds, to hear them"),
    (AssetKind::Music, "Music", "Long tracks, to hear them"),
];

pub struct AssetBrowserModule;

impl Module for AssetBrowserModule {
    fn info(&self) -> Info {
        Info {
            name: "asset_browser",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let browser = Browser {
            texture: registry.slot::<ChosenTexture>().clone(),
            model: registry.slot::<ChosenModel>().clone(),
            kind: AssetKind::Material,
            filter: Filter::All,
            search: String::new(),
            folder: String::new(),
            preview: None,
            reveals: false,
        };
        registry.slot::<Panels>().0.push(Box::new(browser));
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Unused,
    Missing,
}

struct Browser {
    texture: ChosenTexture,
    model: ChosenModel,
    kind: AssetKind,
    filter: Filter,
    /// What people write to find something.
    search: String,
    /// The project that the panel shows.
    folder: String,
    preview: Option<Preview>,
    /// The chosen model should come into view, because the preview has just taken its place.
    reveals: bool,
}

impl Panel for Browser {
    fn name(&self) -> &str {
        "Assets"
    }

    fn draw(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        if self.folder != open.folder {
            self.folder = open.folder.into();
            self.preview = None;
        }
        // Without the part that people have scrolled away.
        let (top, height) = (ui.cursor().top(), ui.clip_rect().height() - 8.0);
        self.choices(ui, open);
        search_field(ui, &mut self.search);
        self.problems(ui, open);
        let is_heard = matches!(self.kind, AssetKind::Sound | AssetKind::Music);
        // Whatever is in view: playing stops if nobody asks.
        let playing = is_heard.then(|| open.library.playing_sound()).flatten();
        let height = height - (ui.cursor().top() - top);
        let search = self.search.trim().to_lowercase();
        let is_found = |name: &str| search.is_empty() || name.to_lowercase().contains(&search);
        if self.filter == Filter::Missing {
            let missing = open.library.missing_assets().iter();
            let missing = missing.filter(|one| one.kind == self.kind && is_found(&one.file));
            return missing_files(ui, open, &Vec::from_iter(missing), height);
        }
        if is_heard {
            let Some(all) = open.library.assets() else {
                return waiting(ui, open);
            };
            let is_wanted = |one: &&Asset| self.filter == Filter::All || one.is_unused();
            let found = of_kind(all, self.kind).iter().filter(is_wanted);
            let found: Vec<_> = found.filter(|one| is_found(&one.name)).collect();
            self.nothing(ui, open, found.is_empty());
            return sounds::rows(ui, open, &found, playing, height);
        }
        let Some(all) = self.pictured(open) else {
            return;
        };
        let is_wanted =
            |name: &&str| self.filter == Filter::All || open.library.is_unused(self.kind, name);
        let found = all.into_iter().filter(|name| is_found(name));
        let found: Vec<_> = found.filter(is_wanted).collect();
        self.nothing(ui, open, found.is_empty());
        match self.kind {
            AssetKind::Model => self.models(ui, open, &found, height, requests),
            _ => {
                let chosen = self.texture.get();
                if let Some(name) = self.grid(ui, open, &found, &chosen, height) {
                    self.texture.set(&name);
                }
            }
        }
    }
}

/// Those of one kind, in a list that is sorted by kind.
fn of_kind(all: &[Asset], kind: AssetKind) -> &[Asset] {
    let start = all.partition_point(|asset| asset.kind < kind);
    let end = all.partition_point(|asset| asset.kind <= kind);
    &all[start..end]
}

/// Whether the project knows by now what it uses.
fn knows_uses(open: &Open) -> bool {
    let all = open.library.assets();
    all.is_some_and(|all| all.is_empty() || all.iter().any(|asset| asset.is_used.is_some()))
}

fn waiting(ui: &mut Ui, open: &Open) {
    if open.library.assets_problem().is_none() {
        ui.weak("Reading the files...");
    }
}

impl Browser {
    /// What to show: the kind, and which of it.
    fn choices(&mut self, ui: &mut Ui, open: &Open) {
        if ui.available_width() >= WIDE {
            ui.horizontal(|ui| {
                self.kinds(ui, open);
                ui.separator();
                self.filters(ui, open);
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                // So that they fit into one row.
                ui.spacing_mut().button_padding.x = 4.0;
                ui.spacing_mut().item_spacing.x = 1.0;
                self.kinds(ui, open);
            });
            ui.horizontal_wrapped(|ui| self.filters(ui, open));
        }
    }

    fn kinds(&mut self, ui: &mut Ui, open: &Open) {
        for (kind, name, hint) in KINDS {
            let choice = ui.selectable_value(&mut self.kind, kind, name);
            if choice.on_hover_text(hint).changed() {
                // Otherwise it would go on where nobody can stop it.
                open.library.stop_sound();
            }
        }
    }

    fn filters(&mut self, ui: &mut Ui, open: &Open) {
        let all = open.library.assets().unwrap_or_default();
        let unused = of_kind(all, self.kind).iter().filter(|one| one.is_unused());
        let missing = open.library.missing_assets().iter();
        let missing = missing.filter(|one| one.kind == self.kind);
        let counted = |name: &str, count: usize| match count {
            0 => name.to_owned(),
            _ => format!("{name} ({count})"),
        };
        for (filter, name, hint) in [
            (
                Filter::All,
                "All".into(),
                "Shows everything that is there".into(),
            ),
            (
                Filter::Unused,
                counted("Unused", unused.count()),
                format!("Shows only what could be removed. {UNUSED}"),
            ),
            (
                Filter::Missing,
                counted("Missing", missing.count()),
                "Shows files that a map, a script or another file names, but that are not there"
                    .into(),
            ),
        ] {
            ui.selectable_value(&mut self.filter, filter, name)
                .on_hover_text(hint);
        }
    }

    /// Why something can't be listed or heard.
    fn problems(&self, ui: &mut Ui, open: &Open) {
        let library = open.library;
        let (own, other) = match self.kind {
            AssetKind::Material => (library.problem(), None),
            AssetKind::Model => (library.models_problem(), None),
            _ => (None, library.sound_problem()),
        };
        let all = library.assets_problem().filter(|all| own != Some(all));
        for problem in own.into_iter().chain(all).chain(other) {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
    }

    /// Says why the list is empty.
    fn nothing(&self, ui: &mut Ui, open: &Open, is_empty: bool) {
        if !is_empty {
            return;
        }
        let is_all = self.filter == Filter::All;
        if !is_all && !knows_uses(open) {
            return waiting(ui, open);
        }
        ui.weak(match self.search.trim().is_empty() {
            false => "Nothing has this name.",
            true if is_all => "The project has none yet.",
            true => "Everything is used.",
        });
    }

    /// The names of the materials or models. `None` until they have been read.
    fn pictured<'a>(&self, open: &Open<'a>) -> Option<Vec<&'a str>> {
        let library = open.library;
        Some(match self.kind {
            AssetKind::Material => library.materials()?.iter().map(|one| &*one.name).collect(),
            _ => library.models()?.iter().map(|one| &*one.name).collect(),
        })
    }

    fn grid(
        &self,
        ui: &mut Ui,
        open: &Open,
        names: &[&str],
        chosen: &str,
        height: f32,
    ) -> Option<String> {
        let hint = match self.kind {
            AssetKind::Model => {
                "Click to look at it and to use it with the tool Model, or drag it into the map"
            }
            _ => "Click to use it with Box and Paint",
        };
        let grid = PictureGrid {
            kind: self.kind,
            names,
            chosen,
            height,
            hint,
            reveals: self.reveals,
        };
        // Each keeps its own place in the list.
        ui.push_id(self.kind, |ui| grid.show(ui, open)).inner
    }

    /// The pictures, and the preview beside or below them.
    fn models(
        &mut self,
        ui: &mut Ui,
        open: &Open,
        names: &[&str],
        height: f32,
        requests: &mut Vec<Request>,
    ) {
        let chosen = self.model.get();
        // The tool Model can choose another one meanwhile.
        if let Some(preview) = self.preview.as_mut().filter(|_| !chosen.is_empty()) {
            preview.follow(&chosen);
        }
        let mut preview = self.preview.take();
        let models = open.library.models().unwrap_or_default();
        let shown = preview.as_mut().and_then(|preview| {
            let model = models.iter().find(|one| one.name == preview.model())?;
            Some((preview, model))
        });
        let had_preview = shown.is_some();
        let mut is_closed = false;
        let clicked = match shown {
            None => self.grid(ui, open, names, &chosen, height),
            Some((preview, model)) if ui.available_width() >= WIDE => {
                let (least, most) = PREVIEW_WIDTH;
                let side = (ui.available_width() * 0.45).clamp(least, most);
                let rest = ui.available_width() - side - ui.spacing().item_spacing.x;
                let down = Layout::top_down(Align::Min);
                ui.horizontal_top(|ui| {
                    let grid = ui.allocate_ui_with_layout(vec2(rest, height), down, |ui| {
                        self.grid(ui, open, names, &chosen, height)
                    });
                    ui.allocate_ui_with_layout(vec2(side, height), down, |ui| {
                        let list = ScrollArea::vertical().id_salt("preview").max_height(height);
                        list.auto_shrink([false; 2]).show(ui, |ui| {
                            is_closed = preview.draw(ui, open, model, height, requests);
                        });
                    });
                    grid.inner
                })
                .inner
            }
            Some((preview, model)) => {
                let top = ui.cursor().top();
                let clicked = self.grid(ui, open, names, &chosen, height * GRID_PART);
                ui.separator();
                let rest = height - (ui.cursor().top() - top);
                // A place of its own, which can be narrower than the grid.
                ui.scope(|ui| is_closed = preview.draw(ui, open, model, rest, requests));
                clicked
            }
        };
        self.reveals = false;
        self.preview = preview.filter(|_| !is_closed);
        if let Some(name) = clicked {
            self.model.set(&name);
            self.reveals = !had_preview;
            match &mut self.preview {
                Some(preview) => preview.follow(&name),
                None => self.preview = Some(Preview::new(&name)),
            }
            ui.ctx().request_repaint();
        }
    }
}

/// Files that are not there, each with what names it first.
fn missing_files(ui: &mut Ui, open: &Open, missing: &[&MissingAsset], height: f32) {
    if missing.is_empty() {
        match knows_uses(open) {
            true => drop(ui.weak("Nothing is missing here.")),
            false => waiting(ui, open),
        }
        return;
    }
    let gap = ui.spacing().item_spacing.y;
    let row = 2.0 * ui.text_style_height(&TextStyle::Body) + gap;
    let list = ScrollArea::vertical()
        .id_salt("missing")
        .max_height(height.max(row))
        .auto_shrink([false; 2]);
    list.show_rows(ui, row, missing.len(), |ui, rows| {
        for missing in &missing[rows] {
            let file = RichText::new(&missing.file).color(ui.visuals().error_fg_color);
            ui.add(Label::new(file).truncate());
            let by = &missing.used_by;
            let by = match missing.line {
                Some(line) => format!("named in {by}, line {line}"),
                None => format!("named in {by}"),
            };
            ui.add(Label::new(RichText::new(by).weak()).truncate());
        }
    });
}
