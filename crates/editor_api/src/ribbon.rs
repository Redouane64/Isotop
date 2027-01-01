// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The ribbon at the top of the window: groups of controls, each with its title below.
//!
//! ```
//! use editor_api::{Icon, Ribbon, RibbonButton, drop_down, egui, rows};
//!
//! fn options(ribbon: &mut Ribbon, grid: &mut f32) {
//!     ribbon.group("Steps", |ui| {
//!         let hint = "How far things move at once";
//!         drop_down(ui, &format!("Move by {grid} m"), hint, |ui| {
//!             for step in [0.5, 1.0] {
//!                 let choice = ui.selectable_value(grid, step, format!("{step} m"));
//!                 if choice.on_hover_text(hint).clicked() {
//!                     ui.close();
//!                 }
//!             }
//!         });
//!     });
//!     ribbon.group("Selected", |ui| {
//!         let copy = ui.add(RibbonButton::new(Icon::Copy, "Copy"));
//!         if copy.on_hover_text("Puts a copy beside it").clicked() {}
//!     });
//! }
//! ```

use crate::Icon;
use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{
    Align, Align2, Button, Color32, FontId, Layout, Popup, PopupCloseBehavior, Pos2, Response,
    RichText, Role, Sense, Separator, SetOpenCommand, StrokeKind, TextWrapMode, Ui, Vec2, Widget,
    WidgetInfo, pos2, vec2,
};

const ICON: f32 = 20.0;
/// Of the texts below the icons.
const TEXT: f32 = 11.5;
/// Of the title below each group.
const TITLE: f32 = 10.0;
/// Of the arrow beside what opens a list.
const ARROW: f32 = 11.0;
/// Of a button without its text.
const NARROW: f32 = 32.0;
/// At least, with its text.
const WIDE: f32 = 48.0;
/// Of one of two rows in a group.
const ROW: f32 = 21.0;
const BETWEEN_ROWS: f32 = 4.0;
/// Between two things in a group.
const GAP: f32 = 2.0;

/// The ribbon, or a part of it. Groups go from left to right.
pub struct Ribbon<'a> {
    ui: &'a mut Ui,
    groups: usize,
}

impl<'a> Ribbon<'a> {
    /// Between two groups, for the line there.
    pub const BETWEEN: f32 = 13.0;
    /// Of what a group holds.
    pub const CONTENT: f32 = 2.0 * ROW + BETWEEN_ROWS;
    /// With the titles.
    pub const HEIGHT: f32 = Self::CONTENT + 14.0;

    /// The window makes it, in a row that goes from left to right.
    pub fn new(ui: &'a mut Ui) -> Self {
        ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
        // Groups are only as wide as what they hold.
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        Self { ui, groups: 0 }
    }

    /// Adds controls with this title below them. They go from left to right, and are as high
    /// as a [`RibbonButton`]. Use [`rows`] to put smaller ones above each other. Leave out a
    /// group that has nothing to offer now only if it is the last one. Otherwise the others
    /// move away from the pointer.
    pub fn group<R>(&mut self, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
        if self.groups > 0 {
            let line = Separator::default().vertical();
            self.ui.add(line.spacing(Self::BETWEEN - 2.0 * GAP));
        }
        self.groups += 1;
        // A list that is open stays open if the title changes.
        let content = self.ui.push_id(self.groups, |ui| {
            let place = vec2(0.0, Self::HEIGHT);
            let layout = Layout::top_down(Align::Min);
            let all = ui.allocate_ui_with_layout(place, layout, |ui| {
                let size = vec2(0.0, Self::CONTENT);
                let row = Layout::left_to_right(Align::Center);
                let content = ui.allocate_ui_with_layout(size, row, |ui| {
                    ui.set_height(Self::CONTENT);
                    ui.spacing_mut().interact_size.y = ROW;
                    ui.spacing_mut().button_padding.y = 1.0;
                    add(ui)
                });
                let size = vec2(title_width(ui, title), Self::HEIGHT - Self::CONTENT);
                let (_, name) = ui.allocate_exact_size(size, Sense::hover());
                // Otherwise it would have the same name as a button, such as Place.
                let text = format!("{title} (group)");
                name.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
                content.inner
            });
            let below = all.response.rect.center_bottom();
            let color = ui.visuals().widgets.noninteractive.text_color();
            let font = FontId::proportional(TITLE);
            ui.painter()
                .text(below, Align2::CENTER_BOTTOM, title, font, color);
            all.inner
        });
        content.inner
    }
}

/// How much room the title of a group takes.
pub fn title_width(ui: &Ui, title: &str) -> f32 {
    width_of(ui, title, TITLE)
}

fn width_of(ui: &Ui, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let text = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::WHITE);
    text.size().x.ceil()
}

/// Two rows of small controls in a group, such as a button above a field. Use
/// `Ui::horizontal` for several in one row.
pub fn rows<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (size, layout) = (
        vec2(0.0, Ribbon::CONTENT),
        Layout::top_down(Align::Min), // Each as wide as it needs to be.
    );
    let all = ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, BETWEEN_ROWS);
        add(ui)
    });
    all.inner
}

/// A small button with the current choice, which opens a list with the others. `text` also
/// says what it is, such as "Turn by 15°". Call `Ui::close` after a choice. A click beside
/// the list closes it too, so it can have fields.
pub fn drop_down<R>(
    ui: &mut Ui,
    text: &str,
    hint: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let arrow = RichText::new(Icon::ChevronDown.letter()).font(Icon::font(ARROW));
    let stays = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let menu = MenuButton::from_button(Button::new((text, arrow))).config(stays);
    let (button, list) = menu.ui(ui, add);
    // Without the letter of the arrow.
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    button.on_hover_text(hint);
    list.map(|list| list.inner)
}

/// A large button with an icon, and its name below.
pub struct RibbonButton<'a> {
    icon: Icon,
    name: &'a str,
    spoken: &'a str,
    has_text: bool,
    is_on: Option<bool>,
    is_choice: bool,
    opens_list: bool,
}

impl<'a> RibbonButton<'a> {
    pub fn new(icon: Icon, name: &'a str) -> Self {
        Self {
            icon,
            name,
            spoken: name,
            has_text: true,
            is_on: None,
            is_choice: false,
            opens_list: false,
        }
    }

    /// One of several that exclude each other. The one that is chosen stands out.
    pub fn choice(self, is_on: bool) -> Self {
        Self {
            is_on: Some(is_on),
            is_choice: true,
            ..self
        }
    }

    /// Another name for screen readers, if something else in the window has the same one.
    pub fn spoken(self, name: &'a str) -> Self {
        Self {
            spoken: name,
            ..self
        }
    }

    /// Without `has_text`, only the icon. Screen readers still know the name, and the
    /// tooltip has to say it.
    pub fn with_text(self, has_text: bool) -> Self {
        Self { has_text, ..self }
    }

    pub fn width(&self, ui: &Ui) -> f32 {
        let arrow = if self.opens_list { ARROW + GAP } else { 0.0 };
        match self.has_text {
            true => (width_of(ui, self.name, TEXT) + arrow + 8.0).max(WIDE),
            false => NARROW,
        }
    }

    /// Opens a list instead, like [`drop_down`].
    pub fn list<R>(mut self, ui: &mut Ui, hint: &str, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        self.opens_list = true;
        let button = ui.add(self).on_hover_text(hint);
        // A click while it is open closes it as any other click outside does: after it was
        // drawn once more. Otherwise a number that someone still writes there would be lost.
        let is_open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&button));
        let opens = (button.clicked() && !is_open).then_some(SetOpenCommand::Bool(true));
        let list = Popup::menu(&button)
            .open_memory(opens)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        list.show(add).map(|list| list.inner)
    }
}

impl Widget for RibbonButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let size = vec2(self.width(ui), Ribbon::CONTENT);
        let (place, button) = ui.allocate_exact_size(size, Sense::click());
        button.widget_info(|| {
            let kind = Role::Button;
            match self.is_on {
                Some(is_on) => WidgetInfo::selected(kind, ui.is_enabled(), is_on, self.spoken),
                None => WidgetInfo::labeled(kind, ui.is_enabled(), self.spoken),
            }
        });
        let visuals = ui.visuals();
        let is_on = self.is_on == Some(true);
        let (fill, color) = if is_on && self.is_choice {
            (visuals.selection.bg_fill, visuals.selection.stroke.color)
        } else if button.is_pointer_button_down_on() {
            let look = &visuals.widgets.active;
            (look.weak_bg_fill, look.text_color())
        } else if button.hovered() {
            let look = &visuals.widgets.hovered;
            (look.weak_bg_fill, look.text_color())
        } else {
            (Color32::TRANSPARENT, visuals.widgets.inactive.text_color())
        };
        let painter = ui.painter();
        painter.rect_filled(place, 3.0, fill);
        if button.has_focus() {
            let line = visuals.selection.stroke;
            painter.rect_stroke(place, 3.0, line, StrokeKind::Inside);
        }
        let text_height = if self.has_text { TEXT + 4.0 } else { 0.0 };
        let icon = place.center() - vec2(0.0, text_height / 2.0);
        let letter = self.icon.letter();
        painter.text(icon, Align2::CENTER_CENTER, letter, Icon::font(ICON), color);
        if self.has_text {
            let below: Pos2 = place.center_bottom() - vec2(0.0, 3.0);
            let left = if self.opens_list { ARROW / 2.0 } else { 0.0 };
            let font = FontId::proportional(TEXT);
            let text = painter.text(
                below - Vec2::X * left,
                Align2::CENTER_BOTTOM,
                self.name,
                font,
                color,
            );
            if self.opens_list {
                let at = pos2(text.right() + GAP, text.center().y);
                let arrow = Icon::ChevronDown.letter();
                painter.text(at, Align2::LEFT_CENTER, arrow, Icon::font(ARROW), color);
            }
        }
        button
    }
}
