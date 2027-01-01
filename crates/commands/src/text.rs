// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Input that people type, and results that they read.

use std::fmt::Write;

use serde_json::Value;

use crate::parse;

/// Whether a value of this kind fits, such as `string`. `schema` is that of one input.
pub fn takes(schema: &Value, kind: &str) -> bool {
    let is_kind = |own: &Value| own == kind;
    let options = ["anyOf", "oneOf"]
        .iter()
        .filter_map(|k| schema[k].as_array());
    match &schema["type"] {
        Value::Array(kinds) => kinds.iter().any(is_kind),
        own => is_kind(own) || options.flatten().any(|option| takes(option, kind)),
    }
}

/// Text stays as it is where the command takes text. Anything else is JSON; if
/// it isn't, the command says what it expected.
pub fn read_value(schema: &Value, text: String) -> Value {
    if takes(schema, "string") {
        return text.into();
    }
    parse(text.as_bytes()).unwrap_or_else(|_| text.into())
}

/// A result for people: one line for each value, and deeper values further to the right.
pub fn to_text(result: &Value) -> String {
    let mut text = String::new();
    write_value(result, 0, &mut text);
    text
}

fn write_value(value: &Value, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    let mut write = |name: &str, value: &Value| {
        let _ = match one_line(value) {
            Some(text) => writeln!(out, "{indent}{name} {text}"),
            None => writeln!(out, "{indent}{name}").map(|()| write_value(value, depth + 1, out)),
        };
    };
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                write(&format!("{name}:"), value);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| write("-", item)),
        _ => {}
    }
}

fn one_line(value: &Value) -> Option<String> {
    let numbers = |items: &Vec<Value>| items.iter().all(Value::is_number);
    Some(match value {
        Value::Null => "none".into(),
        Value::Bool(yes) => if *yes { "yes" } else { "no" }.into(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.replace('\n', " "),
        Value::Array(items) if items.is_empty() => "none".into(),
        Value::Array(items) if numbers(items) => {
            let items: Vec<_> = items.iter().map(Value::to_string).collect();
            items.join(" ")
        }
        Value::Array(_) | Value::Object(_) => return None,
    })
}
