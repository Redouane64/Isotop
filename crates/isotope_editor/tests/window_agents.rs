// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How the window tells agents that it is there, and remembers whether they may connect.

mod editor;

use commands::{Command, Commands, Context};
use editor::*;
use isotope_editor::agents::remembered::recall;
use isotope_editor::window::Editor;
use mcp::client::attend;
use modules::{Module, RegisterError, Registry};
use platform_api::Event;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use std::fs;

const OFF: &str = "Agents can't connect.";
const ON: &str = "Agents can connect.";

/// A click on the switch.
fn switch(at: u32) -> Vec<(u32, Event)> {
    menu(at, "Agents", "Let agents connect")
}

fn open_project(at: u32, name: &'static str) -> Vec<(u32, Event)> {
    let mut events = menu(at, "File", "Open project");
    events.extend(left(at + 13, on(name)));
    events
}

/// What is remembered about a project.
fn remembered(project: &Project, name: &str) -> Option<bool> {
    let folder = project.workspace.join(name).canonicalize().unwrap();
    recall(&project.agents_folder(), &folder)
}

/// Whether the window announces this project, and lets agents in.
fn announces(project: &Project, name: &str) -> Option<bool> {
    let (announced, address) = project.announced()?;
    assert_eq!(announced, name);
    Some(address.is_some())
}

#[test]
fn the_window_announces_itself_and_remembers_the_switch() {
    let mut project = Project::new("announced");
    project.open(20, switch(3), |project, frame, editor| match frame {
        0 => {
            assert_eq!(announces(project, "game"), None);
            editor.announce_in(project.agents_folder());
            assert_eq!(announces(project, "game"), Some(false));
            assert_eq!(remembered(project, "game"), None);
        }
        12 => {
            wait_for_status(editor, frame, ON);
            assert_eq!(announces(project, "game"), Some(true));
        }
        _ => {}
    });
    // Closing the window is no decision.
    assert_eq!(announces(&project, "game"), None);
    assert_eq!(remembered(&project, "game"), Some(true));

    project.open(20, switch(5), |project, frame, editor| match frame {
        0 => {
            editor.announce_in(project.agents_folder());
            wait_for_status(editor, frame, ON);
            assert_eq!(announces(project, "game"), Some(true));
        }
        19 => {
            assert_eq!(editor.agents(), OFF);
            assert_eq!(announces(project, "game"), Some(false));
        }
        _ => {}
    });
    assert_eq!(remembered(&project, "game"), Some(false));
    project.open(5, Vec::new(), |project, frame, editor| {
        if frame == 0 {
            editor.announce_in(project.agents_folder());
        }
        assert_eq!(editor.agents(), OFF);
    });
}

#[test]
fn another_project_decides_for_itself() {
    let mut project = Project::new("inherited");
    project.run(
        "create-project",
        json!({ "folder": "other", "author": "Ada" }),
    );
    let mut events = switch(3);
    events.extend(open_project(20, "other"));
    events.extend(open_project(50, "game"));
    let mut first = None;
    project.open(75, events, |project, frame, editor| match frame {
        0 => editor.announce_in(project.agents_folder()),
        12 => {
            wait_for_status(editor, frame, ON);
            first = project.announced().unwrap().1;
        }
        45 => {
            assert_eq!(editor.agents(), OFF);
            assert_eq!(announces(project, "other"), Some(false));
            assert_eq!(remembered(project, "other"), None);
            assert_eq!(remembered(project, "game"), Some(true));
        }
        74 => {
            wait_for_status(editor, frame, ON);
            let (name, second) = project.announced().unwrap();
            assert_eq!(name, "game");
            assert!(second.is_some() && second != first);
        }
        _ => {}
    });
}

#[test]
fn the_status_says_which_agents_are_there() {
    let mut project = Project::new("attended");
    project.open(20, switch(3), |project, frame, editor| {
        if frame == 0 {
            editor.announce_in(project.agents_folder());
        }
        if frame == 12 {
            wait_for_status(editor, frame, ON);
            let address = project.announced().unwrap().1.unwrap();
            let first = attend(&address, "claude-code").unwrap();
            wait_for_status(editor, frame, "Claude Code is connected.");
            let second = attend(&address, "other").unwrap();
            wait_for_status(editor, frame, "2 agents are connected.");
            drop(first);
            wait_for_status(editor, frame, "other is connected.");
            drop(second);
            wait_for_status(editor, frame, ON);
        }
    });
}

#[test]
fn a_window_that_cannot_announce_itself_goes_on() {
    let mut project = Project::new("unannounced");
    // No folder can be there.
    fs::write(project.agents_folder(), "a file").unwrap();
    project.open(30, switch(5), |project, frame, editor| match frame {
        0 => {
            editor.announce_in(project.agents_folder());
            let why = editor.refused().unwrap();
            assert!(why.starts_with("Agents can't find this window: "), "{why}");
        }
        15 => {
            wait_for_status(editor, frame, ON);
            assert!(editor.refused().is_some());
            project.add("box min 5 5 0  max 6 6 1  texture metal");
        }
        29 => assert_eq!(editor.state(), "Ready"),
        _ => {}
    });
}

#[test]
fn setting_up_claude_code_also_lets_it_in() {
    let mut project = Project::new("set-up");
    let events = menu(3, "Agents", "Connect Claude Code");
    project.open(20, events, |project, frame, editor| match frame {
        0 => {
            editor.play_with("no-such-program".into());
            editor.announce_in(project.agents_folder());
        }
        12 => {
            let why = editor.refused().unwrap();
            assert!(why.contains("connect-claude-code can't start"), "{why}");
            wait_for_status(editor, frame, ON);
            assert_eq!(remembered(project, "game"), Some(true));
        }
        _ => {}
    });
}

/// Has the command that only the program itself adds.
struct Setup;

#[derive(Deserialize, JsonSchema)]
struct Nothing {}

impl Module for Setup {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "test_setup",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let show = |_: &Context, _: Nothing| Ok(json!({ "settings": "{ these }" }));
        let show = Command::read_only("show-agent-setup", "Shows settings.", show);
        Ok(registry.slot::<Commands>().register(show)?)
    }
}

#[test]
fn settings_for_other_agents_are_copied() {
    let mut project = Project::new("copied");
    let events = menu(3, "Agents", "Copy settings for other agents");
    let says = |editor: &Editor| {
        let text = "The settings are copied. Paste them into those of your agent.";
        editor.place_of(text).is_ok()
    };
    project.open_adding(
        &[&Setup],
        Some("game"),
        15,
        events,
        |project, frame, editor| {
            let is_done = frame == 14;
            if frame == 2 || is_done {
                assert_eq!(says(editor), is_done);
                assert_eq!(project.clipboard.as_deref(), is_done.then_some("{ these }"));
            }
            assert_eq!(editor.agents(), OFF);
        },
    );
}
