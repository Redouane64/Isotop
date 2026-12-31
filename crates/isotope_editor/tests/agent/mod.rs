// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Runs the real program as a coding agent would.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// An empty folder that is deleted afterwards, with the settings of nobody.
pub struct Agent(pub PathBuf);

impl Agent {
    pub fn new(test: &str) -> Self {
        let name = format!("isotope-editor-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_isotope-editor"));
        command.args(args).current_dir(&self.0);
        for variable in [
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
        ] {
            command.env(variable, self.0.join("settings"));
        }
        command.env_remove("ISOTOPE_LOG_FOLDER");
        command
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// The exit code, and the only thing on standard output.
    pub fn json(&self, args: &[&str]) -> (i32, Value) {
        let output = self.run(&[args, &["--json"]].concat());
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        let value = serde_json::from_str(&text).unwrap();
        (output.status.code().unwrap(), value)
    }

    pub fn done(&self, args: &[&str]) -> Value {
        let (code, value) = self.json(args);
        assert_eq!(code, 0, "{value}");
        value
    }

    pub fn create_game(&self) {
        self.done(&["create-project", "--folder", "game", "--author", "Ada"]);
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
