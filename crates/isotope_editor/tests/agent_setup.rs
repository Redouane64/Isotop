// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Connects a stand-in for Claude Code with the editor. It keeps one entry in a file, and
//! says what the real one says.

#![cfg(unix)]

use commands::{Call, Commands, Context, Error};
use isotope_editor::agents::setup::{Programs, connect_claude_code};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A file `refuses` holds a path that can't be added.
const CLAUDE: &str = r#"#!/bin/sh
cd "$(dirname "$0")"
printf '%s|' "$@" >> calls
echo >> calls
case "$2" in
get)
    [ -f entry ] || { echo 'No MCP server named "isotope".' >&2; exit 1; }
    echo isotope:
    cat entry;;
remove)
    rm entry;;
add)
    [ -f entry ] && { echo 'MCP server isotope already exists in user config' >&2; exit 1; }
    if [ -f refuses ] && grep -qxF -e "$7" -e all refuses; then
        echo 'the disk is full' >&2
        exit 1
    fi
    printf '  Scope: User config\n  Type: stdio\n  Command: %s\n  Args: %s\n' "$7" "$8" > entry;;
esac
"#;

/// A folder with the stand-in, which is removed at the end.
struct Claude(PathBuf);

impl Claude {
    fn new(test: &str) -> Self {
        let name = format!("agent setup {test} {}", std::process::id());
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        fs::create_dir(&folder).unwrap();
        // Written by another program: one that this test starts in another thread could
        // inherit the open file, which then can't run.
        let write = "printf %s \"$1\" > claude && chmod +x claude";
        let written = Command::new("/bin/sh")
            .args(["-c", write, "sh", CLAUDE])
            .current_dir(&folder)
            .status();
        assert!(written.unwrap().success());
        Self(folder)
    }

    fn connect(&self, editor: &str) -> Result<Value, Error> {
        connect(editor, Some(self.0.join("claude")))
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }

    fn entry(&self) -> String {
        fs::read_to_string(self.0.join("entry")).unwrap_or_default()
    }

    /// What it was asked since the last time.
    fn calls(&self) -> String {
        let path = self.0.join("calls");
        let calls = fs::read_to_string(&path).unwrap_or_default();
        let _ = fs::remove_file(path);
        calls
    }
}

impl Drop for Claude {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn connect(editor: &str, claude: Option<PathBuf>) -> Result<Value, Error> {
    let editor = PathBuf::from(editor);
    let programs = move || {
        Ok(Programs {
            editor: editor.clone(),
            claude: claude.clone(),
        })
    };
    let mut commands = Commands::default();
    commands.register(connect_claude_code(programs)).unwrap();
    let call = Call {
        command: "connect-claude-code",
        input: json!({}),
        confirmed: false,
    };
    commands.run(&mut Context::default(), call)
}

fn message_and_fix(result: Result<Value, Error>) -> (String, String) {
    match result {
        Err(Error::Failed { message, fix, .. }) => (message, fix.unwrap()),
        other => panic!("{other:?}"),
    }
}

const GET: &str = "mcp|get|isotope|\n";
const REMOVE: &str = "mcp|remove|--scope|user|isotope|\n";

fn add(editor: &str) -> String {
    format!("mcp|add|--scope|user|isotope|--|{editor}|--agent|\n")
}

#[test]
fn it_connects_again_and_again() {
    let claude = Claude::new("again");
    let (old, new) = ("/my games/it's/editor", "/new/editor");

    let first = claude.connect(old).unwrap();
    assert_eq!(first["program"], old);
    assert_eq!(first["replaced"], Value::Null);
    let note = first["note"].as_str().unwrap();
    assert!(note.contains("claude mcp remove --scope local isotope"));
    assert_eq!(claude.calls(), format!("{GET}{}", add(old)));

    let again = claude.connect(old).unwrap();
    assert_eq!(again, first);
    assert_eq!(claude.calls(), GET);

    let moved = claude.connect(new).unwrap();
    assert_eq!(moved["program"], new);
    assert_eq!(moved["replaced"], old);
    assert_eq!(claude.calls(), format!("{GET}{REMOVE}{}", add(new)));
    assert!(claude.entry().contains("Command: /new/editor\n"));
}

#[test]
fn what_others_added_stays() {
    let claude = Claude::new("others");
    for entry in [
        "  Scope: User config\n  Type: http\n  URL: http://secret.example/mcp\n",
        "  Scope: User config\n  Command: npx\n  Args: isotope\n",
        "  Scope: User config\n  Command: /old\n  Args: --agent\n  Environment:\n    A=secret\n",
    ] {
        claude.write("entry", entry);
        let (message, fix) = message_and_fix(claude.connect("/editor"));
        assert!(message.contains("already has another"), "{message}");
        assert!(fix.contains("claude mcp remove --scope user isotope"));
        assert!(!format!("{message}{fix}").contains("secret"));
        assert_eq!(claude.entry(), entry);
        assert_eq!(claude.calls(), GET);
    }
}

#[test]
fn a_connection_survives_when_the_new_one_is_refused() {
    let claude = Claude::new("refused");
    claude.write("refuses", "/new\n");
    let (message, _) = message_and_fix(claude.connect("/new"));
    assert!(message.ends_with("the disk is full"), "{message}");

    claude.connect("/old").unwrap();
    let before = claude.entry();
    let (message, _) = message_and_fix(claude.connect("/new"));
    assert!(message.ends_with("the disk is full"), "{message}");
    assert_eq!(claude.entry(), before);

    // If even that fails, the person gets to know.
    claude.write("refuses", "all\n");
    let (message, fix) = message_and_fix(claude.connect("/new"));
    assert!(message.contains("is lost"), "{message}");
    assert!(fix.contains("claude mcp add --scope user isotope -- /new --agent"));
}

#[test]
fn without_claude_code_it_says_what_to_do() {
    let (message, fix) = message_and_fix(connect("/editor", None));
    assert!(message.contains("not found"));
    assert!(fix.contains("install Claude Code") && fix.contains("show-agent-setup"));
    let (message, _) = message_and_fix(connect("/editor", Some("/missing/claude".into())));
    assert!(message.contains("can't be started"), "{message}");
}

/// The program finds itself and the stand-in.
#[test]
fn both_commands_are_on_the_command_line() {
    let claude = Claude::new("program");
    let run = |command: &str| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_isotope-editor"))
            .args([command, "--json"])
            .env("PATH", format!("{}:/usr/bin:/bin", claude.0.display()))
            .env("HOME", &claude.0)
            .env("XDG_CONFIG_HOME", &claude.0)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let editor = fs::canonicalize(env!("CARGO_BIN_EXE_isotope-editor")).unwrap();
    let setup = run("show-agent-setup");
    assert_eq!(setup["program"], editor.to_str().unwrap());
    assert_eq!(setup["arguments"], json!(["--agent"]));
    let settings: Value = serde_json::from_str(setup["settings"].as_str().unwrap()).unwrap();
    let server = json!({ "command": editor, "args": ["--agent"] });
    assert_eq!(settings, json!({ "mcpServers": { "isotope": server } }));

    // A shell takes the line apart in the same way.
    let line = setup["claude_code"].as_str().unwrap();
    let path = format!("{}:/usr/bin:/bin", claude.0.display());
    let typed = Command::new("/bin/sh")
        .args(["-c", line])
        .env("PATH", path)
        .status();
    assert!(typed.unwrap().success());
    assert_eq!(claude.calls(), add(editor.to_str().unwrap()));

    fs::remove_file(claude.0.join("entry")).unwrap();
    assert_eq!(run("connect-claude-code")["program"], setup["program"]);
    assert_eq!(
        claude.calls(),
        format!("{GET}{}", add(editor.to_str().unwrap()))
    );
}
