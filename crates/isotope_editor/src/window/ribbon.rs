// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The ribbon: every tool, and beside them what the chosen one offers, in groups with a
//! title below. A narrow window has only the icons of the tools, and then a menu with the
//! last groups. What people do often without a tool is in the row above, beside the menus.

use super::acts::Act;
use super::*;
use editor_api::{Icon, Ribbon, RibbonButton, title_width};
use ui_egui::egui::{Button, Popup, Separator, TextStyle, WidgetInfo};

/// The ribbon keeps at least this much for what the chosen tool offers, before the tools
/// lose their texts, and then before some of them move into a menu.
const OPTIONS: [f32; 2] = [560.0, 130.0];
/// What a tool offers has room for this much, and scrolls if the window hasn't.
const OPTIONS_WIDTH: f32 = 1264.0;

const BEHIND_FILE: &str = "Choose the tab 3D view to use the tool.";
const NO_TOOL: &str = "Choose a tool to see here what it offers.";
const MORE: &str = "More: The tools that don't fit into this window";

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

impl Group<'_> {
    fn width(&self, ui: &egui::Ui, has_texts: bool) -> f32 {
        let buttons = self.buttons.iter();
        let buttons = buttons.map(|(icon, act)| large(*icon, act, has_texts).width(ui) + 2.0);
        (buttons.sum::<f32>() - 2.0).max(title_width(ui, self.title))
    }

    fn show(self, ribbon: &mut Ribbon, has_texts: bool, asks: &mut Vec<Ask>) {
        ribbon.group(self.title, |ui| {
            for (icon, act) in self.buttons {
                let widget = large(icon, &act, has_texts);
                named(act, has_texts, |act| act.show(ui, widget, asks));
            }
        });
    }
}

fn large<'a>(icon: Icon, act: &Act<'a>, has_text: bool) -> RibbonButton<'a> {
    RibbonButton::new(icon, act.name)
        .choice(act.is_on == Some(true))
        .with_text(has_text)
}

/// Without its text, the tooltip of a button says its name.
fn named<R>(act: Act, has_text: bool, show: impl FnOnce(Act) -> R) -> R {
    if has_text {
        return show(act);
    }
    let named = |text: &str| format!("{}: {text}", act.name);
    let (hint, refusal) = (named(act.hint), act.refusal.map(named));
    show(Act {
        hint: &hint,
        refusal: refusal.as_deref(),
        ..act
    })
}

/// A small button in the row of the menus.
fn slim<'a>(icon: Icon, act: &Act<'a>, has_text: bool, on: egui::Color32) -> Button<'a> {
    let icon = RichText::new(icon.letter()).font(Icon::font(14.0));
    let button = match has_text {
        true => Button::new((icon, act.name)),
        false => Button::new(icon),
    };
    // What is only switched on stands out less than the tool that is chosen.
    match act.is_on {
        Some(true) => button.frame_when_inactive(true).frame(true).fill(on),
        _ => button,
    }
}

impl Shown {
    /// What people do often, but not with a tool: in the row of the menus, which have it too.
    /// Without enough room, only the icons are there, and then only the first ones. `rest`
    /// is the room that the right end of the row needs beside the texts.
    pub(super) fn quick(
        &self,
        ui: &mut egui::Ui,
        docking: &Docking,
        rest: f32,
        asks: &mut Vec<Ask>,
    ) {
        let acts = [
            (Icon::Undo, self.undo()),
            (Icon::Redo, self.redo()),
            (Icon::Play, self.play_here()),
            (Icon::Grid, docking.views_2d()),
            (Icon::Eye, self.marks.show_marks()),
            (Icon::Focus, self.look_at_the_change()),
            (Icon::Robot, self.let_agents_connect()),
        ];
        let gap = ui.spacing().item_spacing.x;
        let padding = 2.0 * ui.spacing().button_padding.x;
        let text_width = |act: &Act| {
            let font = TextStyle::Button.resolve(ui.style());
            let text = act.name.to_owned();
            let text = ui
                .painter()
                .layout_no_wrap(text, font, egui::Color32::WHITE);
            text.size().x + ui.spacing().icon_spacing
        };
        let icon = 14.0 + padding + gap;
        let texts: f32 = acts.iter().map(|(_, act)| text_width(act)).sum();
        let all = icon * acts.len() as f32;
        let has_texts = all + texts + rest <= ui.available_width();
        let on = ui.visuals().widgets.inactive.weak_bg_fill;
        ui.separator();
        for (icon_of, act) in acts {
            if !has_texts && ui.available_width() < icon {
                break;
            }
            let (name, is_on) = (act.name, act.is_on);
            let widget = slim(icon_of, &act, has_texts, on);
            let button = named(act, has_texts, |act| act.show(ui, widget, asks));
            // Without the letter of the icon.
            let kind = egui::Role::Button;
            button.widget_info(|| match is_on {
                Some(is_on) => WidgetInfo::selected(kind, button.enabled(), is_on, name),
                None => WidgetInfo::labeled(kind, button.enabled(), name),
            });
        }
    }

    /// Every tool, and beside them what the chosen one offers.
    pub(super) fn ribbon(&self, ui: &mut egui::Ui, added: &mut Added, asks: &mut Vec<Ask>) {
        ui.set_height(Ribbon::HEIGHT);
        ui.horizontal_top(|ui| {
            self.tools(ui, added, asks);
            ui.add(
                Separator::default()
                    .vertical()
                    .spacing(Ribbon::BETWEEN - 4.0),
            );
            self.options(ui, added, asks);
        });
    }

    fn tools(&self, ui: &mut egui::Ui, added: &Added, asks: &mut Vec<Ask>) {
        let mut groups: Vec<Group> = Vec::new();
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
        let mut rest = Vec::new();
        let space = ui.available_width();
        let width = |groups: &[Group], has_texts| {
            let widths = groups.iter().map(|group| group.width(ui, has_texts));
            widths.sum::<f32>() + Ribbon::BETWEEN * groups.len() as f32
        };
        let has_texts = width(&groups, true) + OPTIONS[0] <= space;
        if width(&groups, has_texts) + OPTIONS[1] > space {
            while width(&groups, false) + 32.0 + Ribbon::BETWEEN + OPTIONS[1] > space
                && let Some(group) = groups.pop()
            {
                rest.insert(0, group);
            }
        }
        let mut ribbon = Ribbon::new(ui);
        for group in groups {
            group.show(&mut ribbon, has_texts, asks);
        }
        if !rest.is_empty() {
            ribbon.group("", |ui| more(ui, rest, asks));
        }
    }

    /// What people can choose for the tool in use.
    fn options(&self, ui: &mut egui::Ui, added: &mut Added, asks: &mut Vec<Ask>) {
        let Some(i) = added.chosen else {
            ui.weak(NO_TOOL);
            return;
        };
        // It would change what was selected before the file came to the front.
        if self.tabs.shown().is_some() {
            ui.weak(BEHIND_FILE);
            return;
        }
        // With a mouse wheel that only goes up and down.
        ui.style_mut().always_scroll_the_only_direction = true;
        let row = ScrollArea::horizontal().id_salt(i).auto_shrink(false);
        row.show(ui, |ui| {
            ui.set_height(Ribbon::HEIGHT);
            // Otherwise fields shrink to what is left of a narrow window.
            ui.set_max_width(ui.available_width().max(OPTIONS_WIDTH));
            ui.horizontal_top(|ui| {
                let mut requests = Vec::new();
                let mut ribbon = Ribbon::new(ui);
                added.tools.0[i].options(&mut ribbon, &self.open(), &mut requests);
                asks.extend(requests.into_iter().map(Ask::RunWith));
            });
        });
    }
}

/// Opens a menu with the groups that don't fit.
fn more(ui: &mut egui::Ui, groups: Vec<Group>, asks: &mut Vec<Ask>) {
    let acts = groups.iter().flat_map(|group| &group.buttons);
    let mut tools = acts.filter(|(_, act)| matches!(act.ask, Ask::ChooseTool(_)));
    let is_on = tools.any(|(_, act)| act.is_on == Some(true));
    let button = RibbonButton::new(Icon::Dots, "More")
        .choice(is_on)
        .with_text(false);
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
