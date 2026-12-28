// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fmt::Write;

use serde_json::Value;

use crate::schema::{describe, join, list, options};
use crate::{CommandInfo, Effect};

pub fn render<'a>(commands: impl Iterator<Item = &'a CommandInfo>) -> String {
    let mut out = String::from("# Commands\n");
    for command in commands {
        let effect = match command.effect {
            Effect::ReadOnly => "Read-only.",
            Effect::ChangesProject => "Changes the project.",
            Effect::NeedsConfirmation => "Needs confirmation.",
        };
        let _ = write!(
            out,
            "\n## {}\n\n{}\n\n{effect}\n",
            command.name, command.description
        );

        let mut rows = String::new();
        add_rows(&command.input_schema, "", true, &mut rows);
        if rows.is_empty() {
            let _ = write!(out, "\nInput: {}.\n", describe(&command.input_schema));
        } else {
            out.push_str(
                "\n| Input | Value | Default | Description |\n| --- | --- | --- | --- |\n",
            );
            out.push_str(&rows);
        }

        let mut rows = String::new();
        add_rows(&command.result_schema, "", false, &mut rows);
        if rows.is_empty() {
            let _ = write!(out, "\nResult: {}.\n", describe(&command.result_schema));
        } else {
            out.push_str("\n| Result | Value | Description |\n| --- | --- | --- |\n");
            out.push_str(&rows);
        }
    }
    out
}

/// One row for each field, including those inside lists, objects and choices.
fn add_rows(schema: &Value, path: &str, input: bool, rows: &mut String) {
    let Value::Object(schema) = schema else {
        return;
    };
    for (name, field) in schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let path = join(path, name);
        let _ = write!(rows, "| `{path}` | {} |", cell(&describe(field)));
        if input {
            let default = match field.get("default") {
                Some(value) => format!("`{value}`"),
                None if list(schema, "required").iter().any(|r| r == name) => "required".into(),
                None => "optional".into(),
            };
            let _ = write!(rows, " {} |", cell(&default));
        }
        let description = field["description"].as_str().unwrap_or_default();
        let _ = writeln!(rows, " {} |", cell(description));
        add_rows(field, &path, input, rows);
    }
    if let Some(items) = schema.get("items") {
        add_rows(items, &format!("{path}[]"), input, rows);
    }
    if let Some(others) = schema.get("additionalProperties") {
        add_rows(others, &join(path, "*"), input, rows);
    }
    for option in options(schema).into_iter().flatten() {
        add_rows(option, path, input, rows);
    }
}

fn cell(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}
