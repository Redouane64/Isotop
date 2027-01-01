// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The tool bar: every tool, and what people do often, in groups of buttons with an icon
//! and a text. A narrow window has only the icons, and then a menu with the last groups.

use super::acts::Act;
use super::*;
use editor_api::Icon;
use ui_egui::egui::{
    Align2, Color32, FontId, Popup, Pos2, Rect, Response, Role, Separator, StrokeKind, UiBuilder,
    Vec2, WidgetInfo, pos2, vec2,
};

const ICON: f32 = 20.0;
/// Of the texts below the icons.
const TEXT: f32 = 11.5;
/// Of the title below each group.
const TITLE: f32 = 10.0;
const BUTTON_HEIGHT: f32 = 42.0;
const HEIGHT: f32 = BUTTON_HEIGHT + 14.0;
/// Of a button without its text.
const NARROW: f32 = 32.0;
/// At least, with its text.
const WIDE: f32 = 48.0;
/// Between two buttons.
const GAP: f32 = 2.0;
/// Between two groups, for the line there.
const BETWEEN: f32 = 11.0;
/// Of the row with what people can choose for a tool.
const OPTIONS: f32 = 24.0;
/// That row has room for this much, and scrolls if the window hasn't.
const OPTIONS_WIDTH: f32 = 1264.0;

const BEHIND_FILE: &str = "Choose the tab 3D view to use the tool.";
const NO_TOOL: &str = "Choose a tool to see here what it offers.";
const MORE: &str = "More: The buttons that don't fit into this window";

struct Group<'a> {
    title: &'a str,
    buttons: Vec<(Icon, Act<'a>)>,
}

/// A place in a list of groups, for one with this title.
fn group<'a, 'b>(groups: &'b mut Vec<Group<'a>>, title: &'a str) -> &'b mut Group<'a> {
    let there = groups.iter().position(|group| group.title == title);
    let i = there.unwrap_or_else(|| {
        let buttons = Vec::new();
        groups.push(Group { title, buttons });
        groups.len() - 1
    });
    &mut groups[i]
}

fn width_of(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let text = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::WHITE);
    text.size().x.ceil()
}

impl Group<'_> {
    fn button_width(ui: &egui::Ui, act: &Act, has_text: bool) -> f32 {
        match has_text {
            true => (width_of(ui, act.name, TEXT) + 8.0).max(WIDE),
            false => NARROW,
        }
    }

    fn buttons_width(&self, ui: &egui::Ui, has_texts: bool) -> f32 {
        let widths = self.buttons.iter();
        let widths = widths.map(|(_, act)| Self::button_width(ui, act, has_texts) + GAP);
        widths.sum::<f32>() - GAP
    }

    fn width(&self, ui: &egui::Ui, has_texts: bool) -> f32 {
        let title = width_of(ui, self.title, TITLE);
        self.buttons_width(ui, has_texts).max(title)
    }

    fn show(self, ui: &mut egui::Ui, has_texts: bool, asks: &mut Vec<Ask>) {
        let size = vec2(self.width(ui, has_texts), HEIGHT);
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        let font = FontId::proportional(TITLE);
        let color = ui.visuals().widgets.noninteractive.text_color();
        let below = place.center_bottom();
        // Not a label: some menus have the same names, and tests find widgets by them.
        ui.painter()
            .text(below, Align2::CENTER_BOTTOM, self.title, font, color);
        let size = vec2(self.buttons_width(ui, has_texts), BUTTON_HEIGHT);
        let middle = pos2(place.center().x, place.top() + size.y / 2.0);
        let row = UiBuilder::new()
            .id_salt(self.title)
            .max_rect(Rect::from_center_size(middle, size))
            .layout(Layout::left_to_right(Align::Center));
        let mut row = ui.new_child(row);
        for (icon, act) in self.buttons {
            let button = RibbonButton {
                icon,
                name: act.name,
                has_text: has_texts,
                width: Self::button_width(ui, &act, has_texts),
                is_on: act.is_on,
                is_tool: matches!(act.ask, Ask::ChooseTool(_)),
            };
            let named = |text: &str| match has_texts {
                true => text.to_owned(),
                false => format!("{}: {text}", act.name),
            };
            let (hint, refusal) = (named(act.hint), act.refusal.map(named));
            let act = Act {
                hint: &hint,
                refusal: refusal.as_deref(),
                ..act
            };
            act.show(&mut row, button, asks);
        }
    }
}

struct RibbonButton<'a> {
    icon: Icon,
    name: &'a str,
    has_text: bool,
    width: f32,
    is_on: Option<bool>,
    /// The one that is chosen stands out more than what is only switched on.
    is_tool: bool,
}

impl egui::Widget for RibbonButton<'_> {
    fn ui(self, ui: &mut egui::Ui) -> Response {
        let (id, place) = ui.allocate_space(vec2(self.width, BUTTON_HEIGHT));
        let button = ui.interact(place, id, Sense::click());
        button.widget_info(|| {
            let kind = Role::Button;
            match self.is_on {
                Some(is_on) => WidgetInfo::selected(kind, ui.is_enabled(), is_on, self.name),
                None => WidgetInfo::labeled(kind, ui.is_enabled(), self.name),
            }
        });
        let visuals = ui.visuals();
        let is_on = self.is_on == Some(true);
        let (fill, color) = if is_on && self.is_tool {
            (visuals.selection.bg_fill, visuals.selection.stroke.color)
        } else if button.is_pointer_button_down_on() {
            let look = &visuals.widgets.active;
            (look.weak_bg_fill, look.text_color())
        } else if button.hovered() {
            let look = &visuals.widgets.hovered;
            (look.weak_bg_fill, look.text_color())
        } else if is_on {
            let look = &visuals.widgets.inactive;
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
            let below: Pos2 = place.center_bottom() - vec2(0.0, 2.0);
            let font = FontId::proportional(TEXT);
            painter.text(below, Align2::CENTER_BOTTOM, self.name, font, color);
        }
        button
    }
}

impl Shown {
    /// The tools first, because a narrow window takes away the last groups.
    fn groups<'a>(&self, docking: &Docking, added: &'a Added) -> Vec<Group<'a>> {
        let mut groups = Vec::new();
        for (i, tool) in added.tools.0.iter().enumerate() {
            let is_on = added.chosen == Some(i);
            let ask = Ask::ChooseTool((!is_on).then_some(i));
            let act = Act {
                is_on: Some(is_on),
                ..Act::new(tool.name(), tool.hint(), ask)
            };
            let group = group(&mut groups, tool.group());
            group.buttons.push((tool.icon(), act));
        }
        for (title, icon, act) in [
            ("Edit", Icon::Undo, self.undo()),
            ("Edit", Icon::Redo, self.redo()),
            ("View", Icon::Grid, docking.views_2d()),
            ("View", Icon::Eye, self.marks.show_marks()),
            ("View", Icon::Focus, self.look_at_the_change()),
            ("Play", Icon::Play, self.play_here()),
            ("Agents", Icon::Robot, self.let_agents_connect()),
        ] {
            group(&mut groups, title).buttons.push((icon, act));
        }
        groups
    }

    pub(super) fn ribbon(
        &self,
        ui: &mut egui::Ui,
        docking: &Docking,
        added: &Added,
        asks: &mut Vec<Ask>,
    ) {
        let mut groups = self.groups(docking, added);
        let mut rest = Vec::new();
        let space = ui.available_width();
        let width = |groups: &[Group], has_texts| {
            let widths = groups.iter().map(|group| group.width(ui, has_texts));
            widths.sum::<f32>() + BETWEEN * groups.len().saturating_sub(1) as f32
        };
        let has_texts = width(&groups, true) <= space;
        if width(&groups, has_texts) > space {
            while width(&groups, false) + BETWEEN + NARROW > space
                && let Some(group) = groups.pop()
            {
                rest.insert(0, group);
            }
        }
        ui.spacing_mut().item_spacing = Vec2::new(GAP, 0.0);
        ui.horizontal(|ui| {
            for (i, group) in groups.into_iter().enumerate() {
                if i > 0 {
                    between(ui);
                }
                group.show(ui, has_texts, asks);
            }
            if !rest.is_empty() {
                between(ui);
                more(ui, rest, asks);
            }
        });
    }

    /// What people can choose for the tool in use. Without one, the row is there too, so
    /// that the map stays where it is.
    pub(super) fn options(&self, ui: &mut egui::Ui, added: &mut Added, asks: &mut Vec<Ask>) {
        ui.set_height(OPTIONS);
        // With a mouse wheel that only goes up and down.
        ui.style_mut().always_scroll_the_only_direction = true;
        let row = ScrollArea::horizontal().id_salt(added.chosen);
        row.show(ui, |ui| {
            ui.set_height(OPTIONS);
            // Otherwise fields shrink to what is left of a narrow window.
            ui.set_max_width(ui.available_width().max(OPTIONS_WIDTH));
            ui.horizontal_centered(|ui| {
                let Some(i) = added.chosen else {
                    ui.weak(NO_TOOL);
                    return;
                };
                // It would change what was selected before the file came to the front.
                if self.tabs.shown().is_some() {
                    ui.weak(BEHIND_FILE);
                    return;
                }
                let mut requests = Vec::new();
                added.tools.0[i].options(ui, &self.open(), &mut requests);
                asks.extend(requests.into_iter().map(Ask::RunWith));
            });
        });
    }
}

fn between(ui: &mut egui::Ui) {
    ui.add(Separator::default().vertical().spacing(BETWEEN - 2.0 * GAP));
}

/// Opens a menu with the groups that don't fit.
fn more(ui: &mut egui::Ui, groups: Vec<Group>, asks: &mut Vec<Ask>) {
    let acts = groups.iter().flat_map(|group| &group.buttons);
    let mut tools = acts.filter(|(_, act)| matches!(act.ask, Ask::ChooseTool(_)));
    let button = RibbonButton {
        icon: Icon::Dots,
        name: "More",
        has_text: false,
        width: NARROW,
        is_on: Some(tools.any(|(_, act)| act.is_on == Some(true))),
        is_tool: true,
    };
    let button = ui.add(button).on_hover_text(MORE);
    Popup::menu(&button).show(|ui| {
        for (i, group) in groups.into_iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            ui.weak(group.title);
            for (_, act) in group.buttons {
                act.entry(ui, asks);
            }
        }
    });
}
