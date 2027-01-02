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

struct Signature {
    inputs: Vec<Parameter>,
    results: Vec<Parameter>,
}

impl From<&Function> for Signature {
    fn from(function: &Function) -> Self {
        Self {
            inputs: function.inputs.clone(),
            results: function.results.clone(),
        }
    }
}

pub fn write(folders: &[Callable]) -> Definitions {
    // By name, each with the folders whose scripts can call it.
    let mut all: BTreeMap<&str, Vec<(&Function, Vec<&str>)>> = BTreeMap::new();
    for Callable { folder, functions } in folders {
        for function in *functions {
            let same_name = all.entry(function.name).or_default();
            let is_same = |other: &Function| {
                format_signature(&Signature::from(other), true)
                    == format_signature(&Signature::from(function), true)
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
    let mut text = String::from("\n");
    for (index, (function, folders)) in same_name.iter().enumerate() {
        if index > 0 {
            text += "---\n";
        }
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
    let kinds = overloads(same_name);
    text + &match &kinds[..] {
        [only] => format!("declare function {name}{}\n", format_signature(only, true)),
        // Any of them will do, because a code editor doesn't know the folder.
        many => {
            let many: Vec<_> = many.iter().map(|s| format_signature(s, false)).collect();
            format!("declare {name}: ({})\n", many.join(") & ("))
        }
    }
}

/// Simplifies the signatures of functions that share a name across folders so Luau's type
/// checker doesn't report overlapping overloads as ambiguous.
fn overloads(same_name: &[(&Function, Vec<&str>)]) -> Vec<Signature> {
    let mut kept: Vec<Signature> = Vec::new();
    for (function, _) in same_name {
        let candidate = Signature::from(*function);
        if kept.iter().any(|existing| subsumes(existing, &candidate)) {
            continue;
        }
        kept.retain(|existing| !subsumes(&candidate, existing));
        kept.push(candidate);
    }
    if let Some(zero_index) = kept.iter().position(|s| s.inputs.is_empty()) {
        let mut zero_results = kept[zero_index].results.clone();
        for (index, other) in kept.iter_mut().enumerate() {
            if index != zero_index
                && other.inputs.iter().all(is_optional)
                && other.results.len() == zero_results.len()
                && let Some(first) = other.inputs.first_mut()
            {
                for (combined, from_other) in zero_results.iter_mut().zip(&other.results) {
                    *combined = common_result(combined, from_other);
                }
                // Calls with no arguments use the 0-argument overload, so require the first
                // argument here to avoid ambiguity on `()`.
                if first.kind != Kind::Any {
                    first.optional = false;
                }
            }
        }
        kept[zero_index].results = zero_results;
    }
    kept
}

fn is_optional(parameter: &Parameter) -> bool {
    parameter.optional || parameter.kind == Kind::Any
}

fn same_type(a: &Parameter, b: &Parameter) -> bool {
    a.kind == b.kind && is_optional(a) == is_optional(b)
}

fn same_results(a: &[Parameter], b: &[Parameter]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_type(a, b))
}

fn accepts(wider: &Parameter, narrower: &Parameter) -> bool {
    wider.kind == Kind::Any
        || (wider.kind == narrower.kind && (wider.optional || !narrower.optional))
}

/// Whether every call valid for `narrower` is also valid for `wider` with the same results.
fn subsumes(wider: &Signature, narrower: &Signature) -> bool {
    same_results(&wider.results, &narrower.results)
        && wider.inputs.len() >= narrower.inputs.len()
        && wider
            .inputs
            .iter()
            .zip(&narrower.inputs)
            .all(|(w, n)| accepts(w, n))
        && wider.inputs[narrower.inputs.len()..]
            .iter()
            .all(is_optional)
}

/// A result type that covers both `a` and `b`.
fn common_result(a: &Parameter, b: &Parameter) -> Parameter {
    let mut result = a.clone();
    result.optional = is_optional(a) || is_optional(b);
    if a.kind == b.kind {
        return result;
    }
    result.kind = match (a.kind, b.kind) {
        (Kind::List(_), Kind::List(_)) => Kind::List(&Kind::Any),
        _ => {
            result.optional = false;
            Kind::Any
        }
    };
    result
}

/// As in a declaration, or else as a type of its own.
fn format_signature(signature: &Signature, is_declaration: bool) -> String {
    let inputs = signature.inputs.iter();
    let inputs = inputs.map(|input| format!("{}: {}", input.name, of(input)));
    let results: Vec<_> = signature.results.iter().map(of).collect();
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
    // In Luau, `any` already includes `nil`. Writing `any?` produces `any | nil`,
    // which type checkers reject where a non-optional type is expected.
    let optional = if parameter.optional && parameter.kind != Kind::Any {
        "?"
    } else {
        ""
    };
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
declare function log(what: any): ()

--- Does
--- something
--- For: scripts
---
--- Does
--- something
--- @param is_on Which
--- For: view-scripts
declare tell: (() -> (Player?, number)) & ((is_on: boolean) -> ())
";
        assert_eq!(text.strip_prefix(START), Some(expected));
    }

    #[test]
    fn overlapping_overloads_are_simplified() {
        let new = |name, kind| Parameter::new(name, kind, "Which");
        let on_server = [
            function(
                "play_sound",
                vec![
                    new("sound", Kind::Text),
                    new("at", Kind::Any),
                    new("distance", Kind::Number).optional(),
                ],
                vec![],
            ),
            function(
                "players",
                vec![
                    new("near", Kind::Vector).optional(),
                    new("distance", Kind::Number).optional(),
                ],
                vec![new("players", Kind::List(&Kind::Player))],
            ),
        ];
        let in_item = [function(
            "play_sound",
            vec![
                new("sound", Kind::Text),
                new("distance", Kind::Number).optional(),
            ],
            vec![],
        )];
        let in_view = [
            function("play_sound", vec![new("name", Kind::Text)], vec![]),
            function(
                "players",
                vec![],
                vec![new("numbers", Kind::List(&Kind::Number))],
            ),
        ];
        let folders = [
            Callable {
                folder: "scripts",
                functions: &on_server,
            },
            Callable {
                folder: "item-scripts",
                functions: &in_item,
            },
            Callable {
                folder: "view-scripts",
                functions: &in_view,
            },
        ];
        let text = write(&folders).text;
        assert!(
            text.contains(
                "declare function play_sound(sound: string, at: any, distance: number?): ()\n"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "declare players: ((near: vector, distance: number?) -> { Player }) & (() -> { any })\n"
            ),
            "{text}"
        );
    }
}
