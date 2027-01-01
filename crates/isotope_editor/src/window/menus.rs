// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The menu bar. egui opens menus with the mouse, and moves up and down in them with
//! the keyboard. This adds the keys that open the first one and go to the next.

use super::acts::Act;
use super::*;
use ui_egui::egui::containers::menu::{MenuState, SubMenuButton};
use ui_egui::egui::{
    Button, Checkbox, FocusDirection, Grid, Id, Label, MenuBar, Modifiers, Popup, TextStyle,
    TextWrapMode, WidgetText,
};

/// Those of the window. Others, for entries of modules, come before the last one.
const TITLES: [&str; 6] = ["File", "Edit", "View", "Play", "Agents", "Help"];

const CONTROLS: &[(&str, &str)] = &[
    ("Look around", "Hold the right mouse button"),
    ("Fly", "Meanwhile, W A S D, E for up and Q for down"),
    ("Fly faster", "Shift"),
    ("Use a tool", "Choose it, and use the left mouse button"),
    (
        "Move, turn or scale what is selected",
        "W, E or R, with the tool Select. Q hides the handles.",
    ),
    (
        "Go along the axes of a turned shape",
        "X, with the tool Select",
    ),
    ("Drag without steps", "Hold Shift meanwhile"),
    ("Cancel a drag", "Escape"),
    ("Delete what is selected", "Delete, with the tool Select"),
    (
        "Move a 2D view",
        "Drag it. While a tool is chosen, use the right mouse button.",
    ),
    ("Zoom in a 2D view", "The mouse wheel"),
    ("Open a menu", "Alt or F10, and then the arrow keys"),
];

/// How high a list in a menu gets before it scrolls.
const LIST: f32 = 300.0;

#[derive(Default)]
pub(super) struct Menus {
    /// Each title and its menu, as the last frame drew them.
    titles: Vec<(Id, Id)>,
    /// Which one is open, by its number.
    open: Option<usize>,
    was_open: bool,
    /// Someone pressed the key that opens or closes them.
    is_toggled: bool,
    /// An entry with a menu of its own has the keyboard, so the right arrow opens that.
    is_at_submenu: bool,
}

impl Menus {
    pub fn toggle(&mut self) {
        self.is_toggled = true;
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.is_toggled = self.is_open();
    }

    /// Runs before the first title, and goes to another menu if a key says so.
    fn follow_keys(&mut self, ctx: &egui::Context) {
        let titles = std::mem::take(&mut self.titles);
        let open = self.open.take().filter(|open| *open < titles.len());
        self.was_open = open.is_some();
        let is_at_submenu = std::mem::take(&mut self.is_at_submenu);
        let mut next = None;
        if std::mem::take(&mut self.is_toggled) {
            Popup::close_all(ctx);
            next = open.is_none().then_some(0);
        } else if let Some(open) = open {
            let menu = titles[open].1;
            let has_submenu = MenuState::from_id(ctx, menu, |state| state.open_item.is_some());
            let pressed = |key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
            if has_submenu || ctx.text_edit_focused() {
                // egui goes in and out of it, or the keys move in the text.
            } else if pressed(egui::Key::ArrowLeft) {
                next = Some((open + titles.len() - 1) % titles.len());
            } else if !is_at_submenu && pressed(egui::Key::ArrowRight) {
                next = Some((open + 1) % titles.len());
            }
        }
        if let Some((title, menu)) = next.and_then(|next| titles.get(next)) {
            Popup::open_id(ctx, *menu);
            ctx.memory_mut(|memory| {
                memory.move_focus(FocusDirection::None);
                memory.request_focus(*title);
            });
        }
    }

    fn menu(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        closes: PopupCloseBehavior,
        content: impl FnOnce(&mut egui::Ui, &mut Self),
    ) {
        let button = ui.button(title);
        let menu = Popup::default_response_id(&button);
        // A pointer that only rests there doesn't take the menu from the keyboard.
        let is_moving = ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
        if self.was_open && button.hovered() && is_moving && !button.clicked() {
            Popup::open_id(ui.ctx(), menu);
        }
        let popup = Popup::menu(&button).close_behavior(closes);
        popup.show(|ui| content(ui, self));
        if Popup::is_id_open(ui.ctx(), menu) {
            self.open = Some(self.titles.len());
        }
        self.titles.push((button.id, menu));
    }

    /// An entry that opens a menu of its own.
    fn submenu(
        &mut self,
        ui: &mut egui::Ui,
        (name, hint): (&str, &str),
        content: impl FnOnce(&mut egui::Ui),
    ) {
        // Otherwise it would close when people click where they want to write.
        let stays = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let (button, _) = SubMenuButton::new(name).config(stays).ui(ui, content);
        self.is_at_submenu |= button.on_hover_text(hint).has_focus();
    }
}

impl Act<'_> {
    pub fn entry(self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let (name, shortcut) = (self.name, self.shortcut);
        // It is beside the name, so the tooltip needs none.
        let act = Self {
            shortcut: "",
            ..self
        };
        let line = if let Some(mut is_on) = act.is_on {
            act.show(ui, Checkbox::new(&mut is_on, name), asks)
        } else if shortcut.is_empty() {
            act.show(ui, Button::new(name), asks)
        } else {
            act.show(ui, Button::new(name).shortcut_text(shortcut), asks)
        };
        // Otherwise the shortcut would be a part of the name.
        ui.ctx().accesskit_node_builder(line.id, |node| {
            node.set_label(name);
            if !shortcut.is_empty() {
                node.set_keyboard_shortcut(shortcut);
            }
        });
        // egui does that only for the mouse.
        if line.clicked() {
            ui.close();
        }
    }
}

impl Shown {
    pub(super) fn menu_bar(
        &mut self,
        ui: &mut egui::Ui,
        asks: &mut Vec<Ask>,
        docking: &mut Docking,
        added: &MenuEntries,
    ) {
        let mut menus = std::mem::take(&mut self.menus);
        menus.follow_keys(ui.ctx());
        MenuBar::new().ui(ui, |ui| {
            let of_modules = added.0.iter().map(|entry| entry.menu.as_str());
            let mut titles = TITLES.to_vec();
            for title in of_modules {
                if !titles.contains(&title) {
                    titles.insert(titles.len() - 1, title);
                }
            }
            for title in titles {
                // For the next choice about the players.
                let closes = match title {
                    "Play" => PopupCloseBehavior::CloseOnClickOutside,
                    _ => PopupCloseBehavior::CloseOnClick,
                };
                menus.menu(ui, title, closes, |ui, menus| {
                    match title {
                        "File" => self.file(ui, menus, asks),
                        "Edit" => {
                            self.undo().entry(ui, asks);
                            self.redo().entry(ui, asks);
                        }
                        "View" => {
                            docking.panels(ui);
                            ui.separator();
                            self.marks.menu(ui, asks);
                            docking.views_2d().entry(ui, asks);
                            docking.reset_layout().entry(ui, asks);
                            self.look_at_the_change().entry(ui, asks);
                        }
                        "Play" => {
                            self.play_here().entry(ui, asks);
                            ui.separator();
                            self.play_menu.show(ui);
                        }
                        "Agents" => {
                            self.let_agents_connect().entry(ui, asks);
                            self.let_agents_point().entry(ui, asks);
                            ui.separator();
                            self.connect_claude_code().entry(ui, asks);
                            self.copy_agent_setup().entry(ui, asks);
                        }
                        "Help" => {
                            controls(ui);
                            ui.separator();
                            self.show_crash_reports().entry(ui, asks);
                        }
                        _ => {}
                    }
                    self.of_modules(ui, title, added, asks);
                });
            }
            let text = format!("Play: {}", self.play_menu.title());
            let status = self.agents.to_string();
            let width = |text: &str| {
                let text = WidgetText::from(text).into_galley(
                    ui,
                    Some(TextWrapMode::Extend),
                    f32::INFINITY,
                    TextStyle::Button,
                );
                text.size().x + 2.0 * ui.spacing().button_padding.x
            };
            let (play, agents) = (width(&text), width(&status));
            self.quick(ui, docking, play + agents, asks);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.reset_style();
                // In a narrow window, it would cover the rest, which has it too.
                if play <= ui.available_width() {
                    self.play_here().show(ui, Button::new(text), asks);
                    let status = ui.add(Label::new(RichText::new(status).weak()).truncate());
                    if let Some(names) = self.agents.names() {
                        status.on_hover_text(names);
                    }
                }
            });
        });
        self.menus = menus;
    }

    fn file(&mut self, ui: &mut egui::Ui, menus: &mut Menus, asks: &mut Vec<Ask>) {
        if !menus.was_open {
            asks.push(Ask::ListProjects);
        }
        let before = asks.len();
        let open = ("Open project", "Lists the projects in the same workspace");
        menus.submenu(ui, open, |ui| self.projects(ui, asks));
        let new = ("New project", "Makes a project in a folder of its own");
        menus.submenu(ui, new, |ui| self.new_project(ui, asks));
        ui.separator();
        let open = ("Open map", "Lists the maps of this project");
        menus.submenu(ui, open, |ui| {
            let list = ScrollArea::vertical().max_height(LIST);
            list.show(ui, |ui| self.maps(ui, asks));
        });
        if asks.len() > before {
            ui.close();
        }
    }

    /// What modules add to one of the menus.
    fn of_modules(&self, ui: &mut egui::Ui, title: &str, added: &MenuEntries, asks: &mut Vec<Ask>) {
        let entries = added.0.iter().enumerate();
        let mut entries = entries.filter(|(_, entry)| entry.menu == title).peekable();
        if entries.peek().is_some() && TITLES.contains(&title) {
            ui.separator();
        }
        for (i, entry) in entries {
            Act::new(&entry.name, &entry.hint, Ask::OfModule(i)).entry(ui, asks);
        }
    }
}

fn controls(ui: &mut egui::Ui) {
    Grid::new("controls").show(ui, |ui| {
        for (what, how) in CONTROLS {
            ui.label(*what);
            ui.weak(*how);
            ui.end_row();
        }
    });
}
