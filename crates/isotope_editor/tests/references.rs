// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Pages that are made from what the engine says about itself, and what it must say for
//! them. Also checks that the guides name every setting that files can have.

use std::collections::HashSet;
use std::fmt::{Display, Write};
use std::path::Path;

use map_text::{Statement, statements};
use world::{EntityType, EntityTypes, Meaning, Property, Role, Value};

const UPDATE: &str = "UPDATE_DOCS=1 cargo test -p isotope_editor --test references";

fn entity_types() -> EntityTypes {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    std::mem::take(registry.slot())
}

/// Compares a page of the documentation with what it should be, or writes it.
fn check_page(file: &str, title: &str, start: &str, rest: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs")
        .join(file);
    let made = format!("This page is made from the code: `{UPDATE}` writes it.");
    let page = format!("# {title}\n\n{start} {made}\n\n{}\n", rest.trim());
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(&path, &page).unwrap();
    }
    let written = std::fs::read_to_string(path).unwrap_or_default();
    assert!(written.replace("\r\n", "\n") == page, "run {UPDATE}");
}

#[test]
fn the_command_reference_is_up_to_date() {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    let list = commands.to_markdown();
    let empty: Vec<_> = list.lines().filter(|line| line.ends_with("|  |")).collect();
    assert!(empty.is_empty(), "without a description: {empty:#?}");
    check_page(
        "command-reference.md",
        "Command reference",
        "All commands of `isotope-editor`, with what goes in and what comes out. \
         [Command line](commands.md) explains how to use them.",
        list.trim_start_matches("# Commands\n"),
    );
}

#[test]
fn the_list_of_entity_types_is_up_to_date() {
    let mut list = "A map can set what is in the table of each type. Scripts on the server \
                    can also read what a type remembers. View scripts can read a value only \
                    if its description says so.\n\n"
        .to_string();
    for entity_type in entity_types().iter() {
        add_type(entity_type, &mut list);
    }
    check_page(
        "entity-types.md",
        "Entity types",
        "All types of entities that the engine brings, such as doors. \
         [Map files](maps.md#entities) explains how to use them.",
        &list,
    );
}

#[test]
fn the_list_of_map_statements_is_up_to_date() {
    let mut list = "A value with the same name as its statement has no name of its own in a \
                    line: what belongs to it comes right after the statement. The values of \
                    an `entity` depend on [its type](entity-types.md).\n\n"
        .to_string();
    for statement in statements() {
        add_statement(statement, &mut list);
    }
    check_page(
        "map-statements.md",
        "Map statements",
        "All statements of a map and their values. \
         [Map files](maps.md) explains how to use them.",
        &list,
    );
}

fn add_type(entity_type: &EntityType, out: &mut String) {
    let (name, description) = (entity_type.name(), entity_type.description());
    let shapes = match entity_type.does_need_shapes() {
        true => "It needs shapes.",
        false => "It needs no shapes.",
    };
    let activated = match entity_type.is_activatable() {
        true => "Others can activate it.",
        false => "Others can't activate it.",
    };
    let description = description.trim_end_matches('.');
    let _ = write!(
        out,
        "## {name}\n\n{description}. {shapes} {activated}\n\n\
         | Setting | Value | Default | Description |\n| --- | --- | --- | --- |\n"
    );
    let (state, settings): (Vec<_>, Vec<_>) =
        (entity_type.properties().iter()).partition(|property| property.role == Role::State);
    for property in &settings {
        add_row(property, &value(property, 1), &default(property), out);
    }
    add_choices(settings.iter().copied(), out);
    if !state.is_empty() {
        out.push_str(
            "\nIt remembers:\n\n| Name | Value | At first | Description |\n| --- | --- | --- | --- |\n",
        );
    }
    for property in state {
        add_row(property, &value(property, 1), &default(property), out);
    }
    out.push('\n');
}

fn add_statement(statement: &Statement, out: &mut String) {
    let _ = write!(
        out,
        "## {}\n\n{}\n\n| Name | Value | Without it | Description |\n| --- | --- | --- | --- |\n",
        statement.name, statement.description
    );
    for setting in &statement.values {
        let property = &setting.property;
        let without = match (setting.is_required, setting.automatic) {
            (true, _) => "required".into(),
            (_, Some(what)) => what.into(),
            _ if setting.words == 0 => "off".into(),
            _ => default(property),
        };
        let mut value = value(property, setting.words);
        if setting.is_whole {
            value = value.replace("a number", "a whole number");
        }
        add_row(property, &value, &without, out);
    }
    for repeat in statement.repeats {
        let words = match repeat.words {
            1 => "1 word".into(),
            words => format!("{words} words"),
        };
        let (name, description) = (repeat.name, repeat.description);
        let _ = writeln!(
            out,
            "| `{name}` | {words}, several times | | {description} |"
        );
    }
    add_choices(statement.values.iter().map(|value| &value.property), out);
    out.push('\n');
}

fn add_row(property: &Property, value: &str, default: &str, out: &mut String) {
    let shared = match property.shared {
        true => " View scripts can read it.",
        false => "",
    };
    let (name, description) = (&property.name, property.description.replace('|', "\\|"));
    let _ = writeln!(
        out,
        "| `{name}` | {value} | {default} | {description}{shared} |"
    );
}

fn add_choices<'a>(properties: impl Iterator<Item = &'a Property>, out: &mut String) {
    for property in properties.filter(|property| !property.allows.choices.is_empty()) {
        let _ = write!(out, "\nChoices of `{}`:\n\n", property.name);
        for choice in &property.allows.choices {
            let _ = writeln!(out, "- {}: {}", written(&choice.name), choice.description);
        }
    }
}

/// What can be written for it, in words.
fn value(property: &Property, words: usize) -> String {
    let allows = &property.allows;
    let mut text: String = match (&property.default, allows.meaning) {
        _ if words == 0 => return "nothing, its name is enough".into(),
        _ if property.role == Role::Links => "names of entities".into(),
        _ if !allows.choices.is_empty() => "one of the choices below".into(),
        (Value::Bool(_), _) => "`true` or `false`".into(),
        (Value::Number(_), Some(Meaning::Facing)) => "a direction: a number".into(),
        (Value::Number(_), _) => "a number".into(),
        (Value::Text(_), Some(Meaning::Music)) => "the name of a piece of music".into(),
        (Value::Text(_), Some(Meaning::Action)) => "the name of an action".into(),
        (Value::Text(_), Some(meaning)) => format!("the name of a {}", meaning.name()),
        // A property has no pair of numbers.
        (Value::Text(_), _) if words == 2 => "2 numbers".into(),
        (Value::Text(_), _) => "a text".into(),
        (Value::Vector(_), Some(Meaning::Color)) => "a color: 3 numbers".into(),
        (Value::Vector(_), Some(Meaning::Place)) => "a place: 3 numbers".into(),
        (Value::Vector(_), _) => "3 numbers".into(),
        (Value::Entity(_), _) => match &allows.type_name {
            Some(name) => format!("the name of an entity of the type `{name}`"),
            None => "the name of an entity".into(),
        },
    };
    text += &match (allows.min, allows.max) {
        (Some(min), Some(max)) => format!(" from {min} to {max}"),
        (Some(min), None) => format!(" of at least {min}"),
        (None, Some(max)) => format!(" of at most {max}"),
        (None, None) => String::new(),
    };
    match allows.unit.as_deref() {
        Some("m") => text += ", in metres",
        Some("s") => text += ", in seconds",
        Some(unit) => text += &format!(", in {unit}"),
        None => {}
    }
    text
}

fn default(property: &Property) -> String {
    match property.default.written() {
        text if text.is_empty() && property.allows.choices.is_empty() => "none".into(),
        text => written(&text),
    }
}

fn written(text: &str) -> String {
    match text {
        "" => "`\"\"`".into(),
        _ => format!("`{text}`"),
    }
}

/// Everything without a description, by its name.
fn undescribed(types: &EntityTypes, statements: &[Statement]) -> Vec<String> {
    let mut all = Vec::new();
    for entity_type in types.iter() {
        let name = format!("entity type {}", entity_type.name());
        all.extend(parts(&name, entity_type.properties()));
        all.push((name, entity_type.description()));
    }
    for statement in statements {
        let name = format!("statement {}", statement.name);
        all.extend(parts(&name, statement.values.iter().map(|v| &v.property)));
        let repeats = statement.repeats.iter();
        all.extend(repeats.map(|repeat| (format!("{name}, {}", repeat.name), repeat.description)));
        all.push((name, statement.description));
    }
    all.retain(|(_, description)| description.trim().is_empty());
    all.into_iter().map(|(name, _)| name).collect()
}

/// The name and description of each property and its choices.
fn parts<'a>(
    owner: &str,
    properties: impl IntoIterator<Item = &'a Property>,
) -> Vec<(String, &'a str)> {
    let mut all = Vec::new();
    for property in properties {
        let name = format!("{owner}, {}", property.name);
        for choice in &property.allows.choices {
            let name = format!("{name}, choice {:?}", choice.name);
            all.push((name, choice.description.as_str()));
        }
        all.push((name, &property.description));
    }
    all
}

#[test]
fn everything_in_a_map_has_a_description() {
    let missing = undescribed(&entity_types(), statements());
    assert!(missing.is_empty(), "without a description: {missing:#?}");
}

#[test]
fn a_missing_description_is_found() {
    let mut types = EntityTypes::default();
    let bad = EntityType::new("bad", " ")
        .property("size", 1.0, "")
        .property("kind", "a", "Which one")
        .choices(&[("a", ""), ("b", "The other")])
        .state("seen", false, "");
    types.register(bad).unwrap();
    let mut statement = map_text::statement("light").unwrap().clone();
    statement.description = "";
    statement.values[0].property.description.clear();
    assert_eq!(
        undescribed(&types, &[statement]),
        [
            "entity type bad, size",
            "entity type bad, kind, choice \"a\"",
            "entity type bad, seen",
            "entity type bad",
            "statement light, at",
            "statement light",
        ]
    );
}

/// Reads a file with an unknown setting, and returns the error.
type Refusal<'a> = &'a dyn Fn(&[u8]) -> String;

/// The parsers refuse an unknown setting with a list of those that they know.
#[test]
fn the_guides_name_every_setting_of_a_file() {
    fn refused<T, E: Display>(read: Result<T, E>) -> String {
        read.err().expect("x is no setting").to_string()
    }
    let project = |file: &[u8]| refused(project::parse::<project::ProjectSettings>(file));
    let player = |file: &[u8]| refused(project::parse::<project::PlayerSettings>(file));
    let machine = |file: &[u8]| refused(project::parse::<project::MachineSettings>(file));
    let menu = |file: &[u8]| refused(menus::Menu::read(file));
    let control = |file: &[u8]| refused(controls::Controls::read(file));
    let setting = |file: &[u8]| refused(settings::GameSettings::read(file));
    let material = |file: &[u8]| refused(material_toml::import(file).map_err(|e| e.message));
    let surface = |file: &[u8]| refused(material_toml::import_surface(file).map_err(|e| e.message));
    let projects = include_str!("../../../docs/projects.md");
    let console = include_str!("../../../docs/console.md");
    let menus = include_str!("../../../docs/menus.md");
    let controls = include_str!("../../../docs/controls.md");
    let settings = include_str!("../../../docs/settings.md");
    let materials = include_str!("../../../docs/materials.md");
    let all: [(&str, Refusal, &[&str]); 9] = [
        (
            projects,
            &project,
            &["", "[play]", "[models]", "[models.character]"],
        ),
        (console, &project, &["[console]"]),
        (projects, &player, &["", "[volume]"]),
        (projects, &machine, &[""]),
        (
            menus,
            &menu,
            &[
                "",
                "[background]",
                "[sounds]",
                "[style]",
                "[style.held]",
                "[[panels]]",
                "[[panels]]\n[[panels.parts]]",
            ],
        ),
        (controls, &control, &["[jump]"]),
        (settings, &setting, &["[subtitles]"]),
        (materials, &material, &[""]),
        (materials, &surface, &[""]),
    ];
    let mut missing = Vec::new();
    for (guide, read, tables) in all {
        let title = guide.lines().next().unwrap();
        let named = code_words(guide);
        for table in tables {
            let error = read(format!("{table}\nx = 1").as_bytes());
            let Some((_, known)) = error.split_once("unknown field `x`, expected ") else {
                panic!("{title}: {table}: {error}");
            };
            // A long message is cut off.
            assert!(known.ends_with('`'), "{error}");
            let known = known.split('`').skip(1).step_by(2);
            let known = known.filter(|name| !named.contains(name));
            missing.extend(known.map(|name| format!("{title}: {table} {name}")));
        }
    }
    assert!(missing.is_empty(), "not in the guides: {missing:#?}");
}

/// All words in the code of a page: in backticks, between fences or indented.
fn code_words(page: &str) -> HashSet<&str> {
    let mut code = Vec::new();
    for (i, text) in page.split("```").enumerate() {
        let is_fenced = i % 2 == 1;
        for line in text.lines() {
            match is_fenced || line.starts_with("    ") {
                true => code.push(line),
                false => code.extend(line.split('`').skip(1).step_by(2)),
            }
        }
    }
    let words = code
        .into_iter()
        .flat_map(|code| code.split(|c: char| !c.is_alphanumeric() && c != '_'));
    words.collect()
}
