// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What people can do with a click in any of the bars. Each is described once, so
//! that it says the same in a menu and on a button.

use super::dialog::open_reports;
use super::*;

pub(super) struct Act<'a> {
    pub name: &'a str,
    /// Its tooltip.
    pub hint: &'a str,
    /// The keys that do the same, or nothing.
    pub shortcut: &'a str,
    /// Why it can't be used now, instead of the tooltip.
    pub refusal: Option<&'a str>,
    /// Of something that is on or off.
    pub is_on: Option<bool>,
    pub ask: Ask,
}

impl<'a> Act<'a> {
    pub fn new(name: &'a str, hint: &'a str, ask: Ask) -> Self {
        Self {
            name,
            hint,
            shortcut: "",
            refusal: None,
            is_on: None,
            ask,
        }
    }

    fn unless(mut self, is_refused: bool, why: &'a str) -> Self {
        self.refusal = self.refusal.or(is_refused.then_some(why));
        self
    }

    /// Asks for it once someone clicks what `widget` draws.
    pub fn show(
        self,
        ui: &mut egui::Ui,
        widget: impl egui::Widget,
        asks: &mut Vec<Ask>,
    ) -> egui::Response {
        let mut response = ui.add_enabled(self.refusal.is_none(), widget);
        response = match self.shortcut {
            "" => response.on_hover_text(self.hint),
            keys => response.on_hover_text(format!("{}\n{keys}", self.hint)),
        };
        if let Some(why) = self.refusal {
            response = response.on_disabled_hover_text(why);
        }
        if response.clicked() {
            asks.push(self.ask);
        }
        response
    }
}

const BEHIND_FILE: &str = "This is for the map, which is behind a file. In the file, press Ctrl+Z \
    or Ctrl+Y, or click Undo save or Redo save.";

impl Shown {
    pub(super) fn undo(&self) -> Act<'static> {
        let hint = "Takes back the last change that was made with a command, also by an agent";
        let act = Act {
            shortcut: "Ctrl+Z",
            ..Act::new("Undo", hint, Ask::Run(UNDO))
        };
        let why = "No command has changed this map, or everything was taken back";
        act.unless(self.steps.0 == 0, why)
            .unless(self.tabs.shown().is_some(), BEHIND_FILE)
    }

    pub(super) fn redo(&self) -> Act<'static> {
        let hint = "Makes the change again that was taken back last (also Ctrl+Shift+Z)";
        let act = Act {
            shortcut: "Ctrl+Y",
            ..Act::new("Redo", hint, Ask::Run(REDO))
        };
        act.unless(self.steps.1 == 0, "Nothing was taken back")
            .unless(self.tabs.shown().is_some(), BEHIND_FILE)
    }

    pub(super) fn look_at_the_change(&self) -> Act<'static> {
        let hint = "Moves the camera to what the last change added or replaced";
        let ask = Ask::LookAt(self.changed.unwrap_or_default());
        let why = "Nothing was added or replaced since the map was opened";
        Act::new("Look at the change", hint, ask).unless(self.changed.is_none(), why)
    }

    pub(super) fn play_here(&self) -> Act<'static> {
        let hint = "Starts the game where the camera is, or else at a player start";
        let act = Act {
            shortcut: "F5",
            ..Act::new("Play here", hint, Ask::Play)
        };
        act.unless(self.is_playing, "The game is already running")
    }

    pub(super) fn let_agents_connect(&self) -> Act<'static> {
        let is_on = self.agents != Status::Off;
        let hint = "Lets coding agents on this computer work on this project, also the next time \
                    that you open it";
        Act {
            is_on: Some(is_on),
            ..Act::new("Let agents connect", hint, Ask::LetAgentsConnect(!is_on))
        }
    }

    pub(super) fn show_crash_reports(&self) -> Act<'static> {
        let hint = "Opens the folder with the logs, and with a report for each time that Isotope \
                    crashed. Nothing is sent to anyone.";
        Act::new("Show crash reports", hint, Ask::RunWith(open_reports()))
    }
}

impl Shown {
    pub(super) fn let_agents_point(&self) -> Act<'static> {
        let are_away = self.agents == Status::Off;
        let hint = "Lets agents that are connected show you something in this window. It never \
                    changes the map, and the bottom of the window says when an agent did it.";
        let ask = Ask::LetAgentsPoint(!self.may_point);
        let act = Act {
            is_on: Some(self.may_point && !are_away),
            ..Act::new("Let agents select and move the view", hint, ask)
        };
        act.unless(are_away, "Let agents connect first")
    }

    pub(super) fn connect_claude_code(&self) -> Act<'static> {
        let hint = "Sets up Claude Code on this computer, once for all projects, and lets agents \
                    connect to this one";
        Act::new("Connect Claude Code", hint, Ask::ConnectClaudeCode)
    }

    pub(super) fn copy_agent_setup(&self) -> Act<'static> {
        let hint = "Copies what other coding agents need in their settings, once for all projects";
        Act::new("Copy settings for other agents", hint, Ask::CopyAgentSetup)
    }
}

impl Marks {
    pub(super) fn show_marks(&self) -> Act<'static> {
        let hint = "Shows marks in the 3D view for what players never see. Without them, you see \
                    the map as players do.";
        Act {
            is_on: Some(!self.are_hidden),
            ..Act::new("Show marks", hint, Ask::ShowMarks(self.are_hidden))
        }
    }
}

impl Docking {
    pub(super) fn views_2d(&self) -> Act<'static> {
        let is_on = self.has_2d_views;
        let hint =
            "Shows the map from above, from the front and from the right, next to the 3D view";
        Act {
            is_on: Some(is_on),
            ..Act::new("2D views", hint, Ask::Show2dViews(!is_on))
        }
    }

    pub(super) fn reset_layout(&self) -> Act<'static> {
        let hint = "Puts every panel back to where it was at the start";
        Act::new("Reset layout", hint, Ask::ResetLayout)
    }
}
