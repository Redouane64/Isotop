// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Describes the functions of the engine to code editors with luau-lsp.

use script_api::{Callable, Definitions, Function, Kind, Parameter};
use std::collections::BTreeMap;

const START: &str = "\
--- Made by Isotope: `isotope-editor write-definitions` writes this file again.

--- Something in the world. Only the engine can make one.
declare extern type Entity with
end

--- Someone who plays, or did. Only the engine can make one.
declare extern type Player with
end
";

pub fn write(folders: &[Callable]) -> Definitions {
    // By name, each with the folders whose scripts can call it.
    let mut all: BTreeMap<&str, Vec<(&Function, Vec<&str>)>> = BTreeMap::new();
    for Callable { folder, functions } in folders {
        for function in *functions {
            let same_name = all.entry(function.name).or_default();
            let is_same = |other: &Function| {
                signature(other, true) == signature(function, true)
                    && other.description == function.description
            };
            match same_name.iter_mut().find(|(other, _)| is_same(other)) {
                Some((_, folders)) => folders.push(folder),
                None => same_name.push((function, vec![folder])),
            }
        }
    }
    let functions = all.values().map(|same_name| declare(same_name));
    Definitions {
        file: "isotope.d.luau",
        text: START.to_string() + &functions.collect::<String>(),
    }
}

fn declare(same_name: &[(&Function, Vec<&str>)]) -> String {
    let mut text = String::new();
    for (function, folders) in same_name {
        text += "\n";
        // A line break would end the comment.
        for line in function.description.lines() {
            text += &format!("--- {line}\n");
        }
        for input in &function.inputs {
            let description = input.description.replace(['\r', '\n'], " ");
            text += &format!("--- @param {} {description}\n", input.name);
        }
        text += &format!("--- For: {}\n", folders.join(", "));
    }
    let name = same_name[0].0.name;
    let mut kinds: Vec<_> = same_name.iter().map(|(f, _)| signature(f, false)).collect();
    kinds.dedup();
    text + &match &kinds[..] {
        [_] => format!(
            "declare function {name}{}\n",
            signature(same_name[0].0, true)
        ),
        // Any of them will do, because a code editor doesn't know the folder.
        _ => format!("declare {name}: ({})\n", kinds.join(") & (")),
    }
}

/// As in a declaration, or else as a type of its own.
fn signature(function: &Function, is_declaration: bool) -> String {
    let inputs = function.inputs.iter();
    let inputs = inputs.map(|input| format!("{}: {}", input.name, of(input)));
    let results: Vec<_> = function.results.iter().map(of).collect();
    let results = match &results[..] {
        [result] => result.clone(),
        results => format!("({})", results.join(", ")),
    };
    let arrow = if is_declaration { ":" } else { " ->" };
    format!(
        "({}){arrow} {results}",
        inputs.collect::<Vec<_>>().join(", ")
    )
}

fn of(parameter: &Parameter) -> String {
    let optional = if parameter.optional { "?" } else { "" };
    name(parameter.kind) + optional
}

fn name(kind: Kind) -> String {
    match kind {
        Kind::Bool => "boolean".into(),
        Kind::Number => "number".into(),
        Kind::Text => "string".into(),
        Kind::Vector => "vector".into(),
        Kind::Entity => "Entity".into(),
        Kind::Player => "Player".into(),
        Kind::List(kind) => format!("{{ {} }}", name(*kind)),
        Kind::Any => "any".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn function(name: &'static str, inputs: Vec<Parameter>, results: Vec<Parameter>) -> Function {
        Function {
            name,
            description: "Does\nsomething",
            inputs,
            results,
        }
    }

    #[test]
    fn functions_become_declarations() {
        let new = |name, kind| Parameter::new(name, kind, "Which");
        let find = function(
            "find",
            vec![
                new("name", Kind::Text),
                new("near", Kind::Vector).optional(),
            ],
            vec![new("all", Kind::List(&Kind::Entity))],
        );
        let log = function("log", vec![new("what", Kind::Any).optional()], vec![]);
        let who = vec![
            new("who", Kind::Player).optional(),
            new("far", Kind::Number),
        ];
        let on_server = [find, function("tell", vec![], who), log.clone()];
        let in_view = [
            log,
            function("tell", vec![new("is_on", Kind::Bool)], vec![]),
        ];
        let folders = [("scripts", &on_server[..]), ("view-scripts", &in_view)];
        let folders = folders.map(|(folder, functions)| Callable { folder, functions });
        let text = write(&folders).text;

        let expected = "
--- Does
--- something
--- @param name Which
--- @param near Which
--- For: scripts
declare function find(name: string, near: vector?): { Entity }

--- Does
--- something
--- @param what Which
--- For: scripts, view-scripts
declare function log(what: any?): ()

--- Does
--- something
--- For: scripts

--- Does
--- something
--- @param is_on Which
--- For: view-scripts
declare tell: (() -> (Player?, number)) & ((is_on: boolean) -> ())
";
        assert_eq!(text.strip_prefix(START), Some(expected));
    }
}
