// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Checks input against the JSON Schema that callers see. `prepare` refuses a
//! schema that uses anything `check_value` doesn't enforce, so the published
//! schema is always the whole truth.

use schemars::{JsonSchema, generate::SchemaSettings};
use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value, json};

use crate::error::{Error, Problem, shorten};

/// In one input, and in the JSON text of one.
pub const MAX_BYTES: usize = 1024 * 1024;
const MAX_DEPTH: usize = 32;
const MAX_PROBLEMS: usize = 20;
const UNKNOWN_FIELD: &str = "an unknown field";

pub fn of_input<T: JsonSchema>() -> Value {
    generate::<T>(SchemaSettings::draft2020_12().for_deserialize())
}

pub fn of_result<T: JsonSchema>() -> Value {
    generate::<T>(SchemaSettings::draft2020_12().for_serialize())
}

fn generate<T: JsonSchema>(settings: SchemaSettings) -> Value {
    let settings = settings.with(|s| {
        s.inline_subschemas = true;
        s.meta_schema = None;
    });
    let mut schema = settings.into_generator().into_root_schema_for::<T>();
    schema.remove("title");
    schema.to_value()
}

pub fn prepare_input(schema: &mut Value) -> Result<(), String> {
    if schema["type"] != "object" {
        return Err("the input must be a struct with named fields".into());
    }
    prepare(schema, "input", false)
}

pub fn prepare_result(schema: &mut Value) -> Result<(), String> {
    prepare(schema, "result", false)
}

/// Refuses what can't be checked or isn't described, closes objects to unknown
/// fields, and spells out number ranges. In an enum's variant the fields need
/// no description, because serde adds fields there that can't have one.
fn prepare(schema: &mut Value, path: &str, variant: bool) -> Result<(), String> {
    let Value::Object(schema) = schema else {
        return Ok(()); // `true`: any value
    };
    for (keyword, value) in schema.iter_mut() {
        match keyword.as_str() {
            "type" | "const" | "enum" | "required" | "minimum" | "maximum" | "minLength"
            | "maxLength" | "minItems" | "maxItems" => {}
            "title" | "description" | "default" | "format" => {}
            "properties" => {
                for (name, field) in value.as_object_mut().into_iter().flatten() {
                    let path = join(path, name);
                    prepare(field, &path, false)?;
                    if !variant && field["description"].as_str().is_none_or(str::is_empty) {
                        return Err(format!("{path} has no description; add a doc comment"));
                    }
                }
            }
            "items" => prepare(value, &format!("{path}[]"), false)?,
            "additionalProperties" => prepare(value, &join(path, "*"), false)?,
            "anyOf" | "oneOf" => {
                for option in value.as_array_mut().into_iter().flatten() {
                    prepare(option, path, keyword == "oneOf")?;
                }
            }
            "$ref" => {
                return Err(format!(
                    "{path}: types that contain themselves are not supported"
                ));
            }
            other => {
                return Err(format!(
                    "{path}: {other:?} in a JSON Schema is not supported"
                ));
            }
        }
    }
    // `check_value` looks only at the options, and closes each one to the fields
    // around it, so no correct input would fit.
    let is_note = |k: &str| matches!(k, "title" | "description" | "default");
    if options(schema).is_some() && schema.keys().filter(|k| !is_note(k)).count() > 1 {
        return Err(format!(
            "{path}: a flattened enum is not supported; make it a normal field"
        ));
    }
    // An optional struct has the types "object" and "null".
    let is_object =
        |t: &Value| t == "object" || t.as_array().is_some_and(|t| t.contains(&json!("object")));
    if schema.get("type").is_some_and(is_object) {
        schema.entry("additionalProperties").or_insert(json!(false));
    }
    let range = match schema.get("format").and_then(Value::as_str) {
        Some("int64" | "int") => Some((json!(i64::MIN), json!(i64::MAX))),
        Some("int32") => Some((json!(i32::MIN), json!(i32::MAX))),
        Some("uint32") => Some((json!(0), json!(u32::MAX))),
        _ => None,
    };
    if let Some((min, max)) = range {
        schema.entry("minimum").or_insert(min);
        schema.entry("maximum").or_insert(max);
    }
    Ok(())
}

/// Reads input that was sent as JSON text. The text may be as long as the input.
pub fn parse(text: &[u8]) -> Result<Value, Error> {
    if text.len() > MAX_BYTES {
        return Err(too_large());
    }
    serde_json::from_slice(text).map_err(|error| {
        invalid(vec![Problem {
            field: "input".into(),
            expected: "JSON".into(),
            found: format!("something else: {error}"),
        }])
    })
}

fn too_large() -> Error {
    invalid(vec![Problem {
        field: "input".into(),
        expected: format!("at most {MAX_BYTES} bytes and {MAX_DEPTH} levels"),
        found: "a larger input".into(),
    }])
}

/// Reports up to `MAX_PROBLEMS` problems.
pub fn check(schema: &Value, input: &Value) -> Result<(), Error> {
    if !fits(input, MAX_DEPTH, &mut { MAX_BYTES }) {
        return Err(too_large());
    }
    let mut problems = Vec::new();
    check_value(schema, input, "", &mut problems);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(invalid(problems))
    }
}

/// Catches what the schema can't express, such as a type's own parsing rules.
pub fn read<T: DeserializeOwned>(input: Value) -> Result<T, Error> {
    serde_path_to_error::deserialize(input).map_err(|error| {
        let field = match error.path().to_string() {
            path if path == "." => "input".into(),
            path => shorten(&path),
        };
        let message = error.inner().to_string();
        let (found, expected) = message
            .rsplit_once(", expected ")
            .unwrap_or((&message, "a valid value"));
        invalid(vec![Problem {
            field,
            expected: shorten(expected),
            found: shorten(found),
        }])
    })
}

fn invalid(problems: Vec<Problem>) -> Error {
    Error::InvalidInput { problems }
}

/// Stops at the limits, so it is safe on input of any size.
fn fits(value: &Value, depth: usize, bytes: &mut usize) -> bool {
    let own = match value {
        Value::String(text) => text.len(),
        _ => 0,
    };
    // Each value takes at least a byte and a separator in JSON.
    let Some(left) = bytes.checked_sub(own + 2) else {
        return false;
    };
    *bytes = left;
    match value {
        Value::Array(items) => depth > 0 && items.iter().all(|v| fits(v, depth - 1, bytes)),
        Value::Object(fields) => {
            depth > 0
                && fields.iter().all(|(name, v)| {
                    *bytes = bytes.saturating_sub(name.len());
                    fits(v, depth - 1, bytes)
                })
        }
        _ => true,
    }
}

fn check_value(schema: &Value, value: &Value, path: &str, problems: &mut Vec<Problem>) {
    let Value::Object(schema) = schema else {
        return; // `true`: any value
    };
    if problems.len() >= MAX_PROBLEMS {
        return;
    }
    if let Some(options) = options(schema) {
        return check_options(options, value, path, problems);
    }
    if !matches(schema, value) {
        problems.push(problem(path, describe_object(schema), value));
        return;
    }
    match value {
        Value::Object(fields) => check_fields(schema, fields, path, problems),
        Value::Array(items) => {
            if let Some(item) = schema.get("items") {
                for (i, value) in items.iter().enumerate() {
                    check_value(item, value, &format!("{path}[{i}]"), problems);
                }
            }
        }
        _ => {}
    }
}

fn check_fields(
    schema: &Map<String, Value>,
    fields: &Map<String, Value>,
    path: &str,
    problems: &mut Vec<Problem>,
) {
    let no_fields = Map::new();
    let known = schema
        .get("properties")
        .and_then(Value::as_object)
        .unwrap_or(&no_fields);
    for name in list(schema, "required").iter().filter_map(Value::as_str) {
        if !fields.contains_key(name) {
            problems.push(Problem {
                field: join(path, name),
                expected: known.get(name).map_or_else(|| "a value".into(), describe),
                found: "nothing".into(),
            });
        }
    }
    let others = schema.get("additionalProperties");
    for (name, value) in fields {
        if problems.len() >= MAX_PROBLEMS {
            return;
        }
        let path = join(path, name);
        match known.get(name).or(others) {
            Some(Value::Bool(false)) => {
                problems.push(Problem {
                    field: path,
                    expected: only_fields(known),
                    found: UNKNOWN_FIELD.into(),
                });
            }
            Some(schema) => check_value(schema, value, &path, problems),
            None => {}
        }
    }
}

fn only_fields(known: &Map<String, Value>) -> String {
    let names: Vec<_> = known.keys().map(String::as_str).collect();
    match names[..] {
        [] => "no fields".into(),
        _ => format!("only the fields {}", names.join(", ")),
    }
}

/// When no option fits, reports the part no option accepts, or else the
/// problems of the closest option.
fn check_options(options: &[Value], value: &Value, path: &str, problems: &mut Vec<Problem>) {
    let mut failures = Vec::new();
    for option in options {
        let mut failure = Vec::new();
        check_value(option, value, path, &mut failure);
        if failure.is_empty() {
            return;
        }
        failures.push(failure);
    }
    if let Some(shared) = shared_problem(&failures) {
        return problems.push(shared);
    }
    let here = field(path);
    let distance = |option: &Value, failure: &[Problem]| {
        let far = is_other_variant(option, value) || failure.iter().any(|p| p.field == here);
        (far, failure.len())
    };
    let tried = || options.iter().zip(&failures);
    let least = tried().map(|(o, f)| distance(o, f)).min();
    let (closest, mut failures): (Vec<_>, Vec<_>) = tried()
        .filter(|(o, f)| Some(distance(o, f)) == least)
        .map(|(option, failure)| (option, failure.clone()))
        .unzip();
    if let Some(shared) = shared_problem(&failures) {
        return problems.push(shared);
    }
    // Equally close, such as for a misspelled variant: name the fields of each.
    let fields: Vec<_> = closest
        .iter()
        .filter_map(|option| option["properties"].as_object())
        .collect();
    if fields.len() > 1 {
        let expected = either(fields.into_iter().map(only_fields));
        problems.push(problem(path, expected, value));
    } else if let Some(first) = failures.first_mut() {
        problems.append(first);
    }
}

/// Whether a tag such as `kind` names another variant than this one.
fn is_other_variant(option: &Value, value: &Value) -> bool {
    let fields = option["properties"].as_object();
    fields.into_iter().flatten().any(|(name, field)| {
        let tag = field.get("const").zip(value.get(name));
        tag.is_some_and(|(only, found)| only != found)
    })
}

/// A value that every option refuses, with what each of them expects there.
fn shared_problem(failures: &[Vec<Problem>]) -> Option<Problem> {
    let candidates = failures
        .first()?
        .iter()
        .filter(|p| p.found != UNKNOWN_FIELD);
    candidates.into_iter().find_map(|shared| {
        let same = failures.iter().map(|failure| {
            let mut problems = failure.iter();
            problems.find(|p| p.field == shared.field && p.found == shared.found)
        });
        let same: Vec<_> = same.collect::<Option<_>>()?;
        Some(Problem {
            expected: either(same.iter().map(|p| p.expected.clone())),
            ..shared.clone()
        })
    })
}

fn matches(schema: &Map<String, Value>, value: &Value) -> bool {
    let types = match schema.get("type") {
        Some(Value::Array(types)) => types,
        Some(one) => std::slice::from_ref(one),
        None => &[],
    };
    let within = |amount: &Number, min, max| {
        let limit = |keyword| schema.get(keyword).and_then(Value::as_number);
        limit(min).is_none_or(|min| at_most(min, amount))
            && limit(max).is_none_or(|max| at_most(amount, max))
    };
    (types.is_empty() || types.iter().any(|t| has_type(value, t)))
        && schema.get("const").is_none_or(|only| only == value)
        && (!schema.contains_key("enum") || list(schema, "enum").contains(value))
        && match value {
            Value::Number(number) => number.as_f64().is_some_and(|n| {
                let fits =
                    schema.get("format").is_none_or(|f| f != "float") || (n as f32).is_finite();
                fits && within(number, "minimum", "maximum")
            }),
            Value::String(text) => within(&text.chars().count().into(), "minLength", "maxLength"),
            Value::Array(items) => within(&items.len().into(), "minItems", "maxItems"),
            _ => true,
        }
}

/// Compares whole numbers exactly; as `f64`, large ones would be rounded.
fn at_most(a: &Number, b: &Number) -> bool {
    match (a.as_i128(), b.as_i128()) {
        (Some(a), Some(b)) => a <= b,
        _ => a.as_f64() <= b.as_f64(),
    }
}

fn has_type(value: &Value, name: &Value) -> bool {
    match value {
        Value::Null => name == "null",
        Value::Bool(_) => name == "boolean",
        Value::Number(n) => name == "number" || (name == "integer" && !n.is_f64()),
        Value::String(_) => name == "string",
        Value::Array(_) => name == "array",
        Value::Object(_) => name == "object",
    }
}

/// The accepted values in words, such as "a whole number from 1 to 8".
pub fn describe(schema: &Value) -> String {
    match schema {
        Value::Object(schema) => describe_object(schema),
        _ => "any value".into(),
    }
}

fn describe_object(schema: &Map<String, Value>) -> String {
    if let Some(options) = options(schema) {
        return either(options.iter().map(describe));
    }
    if let Some(only) = schema.get("const") {
        return only.to_string();
    }
    if schema.contains_key("enum") {
        return either(list(schema, "enum").iter().map(Value::to_string));
    }
    let range = |min, max, unit| match (schema.get(min), schema.get(max)) {
        (Some(min), Some(max)) if min == max => format!(" of {min}{unit}"),
        (Some(min), Some(max)) => format!(" from {min} to {max}{unit}"),
        (Some(min), None) => format!(" of at least {min}{unit}"),
        (None, Some(max)) => format!(" of at most {max}{unit}"),
        (None, None) => String::new(),
    };
    let describe_type = |name: &Value| match name.as_str().unwrap_or_default() {
        "null" => "null".into(),
        "boolean" => "true or false".into(),
        "integer" => format!("a whole number{}", range("minimum", "maximum", "")),
        "number" => format!("a number{}", range("minimum", "maximum", "")),
        "string" => format!("text{}", range("minLength", "maxLength", " characters")),
        "array" => {
            let count = range("minItems", "maxItems", " items");
            let each = schema
                .get("items")
                .map_or_else(|| "any value".into(), describe);
            format!("a list{count} (each: {each})")
        }
        _ => match schema.get("additionalProperties") {
            Some(Value::Bool(false)) if !schema.contains_key("properties") => {
                "an empty object".into()
            }
            Some(each @ Value::Object(_)) => format!("an object (each value: {})", describe(each)),
            _ => "an object".into(),
        },
    };
    match schema.get("type") {
        Some(Value::Array(types)) => either(types.iter().map(describe_type)),
        Some(one) => describe_type(one),
        None => "any value".into(),
    }
}

fn either(choices: impl Iterator<Item = String>) -> String {
    let mut distinct: Vec<String> = Vec::new();
    for choice in choices {
        if !distinct.contains(&choice) {
            distinct.push(choice);
        }
    }
    distinct.join(" or ")
}

pub fn options(schema: &Map<String, Value>) -> Option<&Vec<Value>> {
    schema.get("anyOf").or(schema.get("oneOf"))?.as_array()
}

pub fn list<'a>(schema: &'a Map<String, Value>, keyword: &str) -> &'a [Value] {
    schema
        .get(keyword)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn problem(path: &str, expected: String, value: &Value) -> Problem {
    let found = match value {
        Value::Array(_) => "a list".into(),
        Value::Object(_) => "an object".into(),
        // Shortened first, so that a long text is not copied whole.
        Value::String(text) => format!("{:?}", shorten(text)),
        other => other.to_string(),
    };
    Problem {
        field: field(path),
        expected,
        found,
    }
}

fn field(path: &str) -> String {
    if path.is_empty() {
        "input".into()
    } else {
        path.into()
    }
}

pub fn join(path: &str, name: &str) -> String {
    let name = shorten(name);
    if path.is_empty() {
        name
    } else {
        format!("{path}.{name}")
    }
}
