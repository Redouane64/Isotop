// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Kind, MAX_LIST, Value};
use serde::{Serialize, Serializer};
use std::fmt;

/// Describes a function of the engine, for languages, people and coding agents.
#[derive(Clone, Debug, Serialize)]
pub struct Function {
    /// Small letters, digits and `_`, which every language can write.
    pub name: &'static str,
    pub description: &'static str,
    pub inputs: Vec<Parameter>,
    pub results: Vec<Parameter>,
}

/// An input or a result.
#[derive(Clone, Debug, Serialize)]
pub struct Parameter {
    pub name: &'static str,
    pub kind: Kind,
    /// Whether it can be [`Value::Nothing`].
    pub optional: bool,
    pub description: &'static str,
}

impl Parameter {
    pub fn new(name: &'static str, kind: Kind, description: &'static str) -> Self {
        Self {
            name,
            kind,
            optional: false,
            description,
        }
    }

    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    fn check(&self, value: &Value) -> Result<(), String> {
        let (name, expected) = (self.name, self.kind);
        match value.kind() {
            None if self.optional => Ok(()),
            None => Err(format!("`{name}` is missing, it must be: {expected}")),
            Some(found) if !expected.takes(found) => {
                Err(format!("`{name}` must be: {expected}, not: {found}"))
            }
            Some(_) if !value.is_finite() => Err(format!("`{name}` is not a finite number")),
            Some(_) => match value {
                Value::List(values) => self.check_list(values),
                _ => Ok(()),
            },
        }
    }

    fn check_list(&self, values: &[Value]) -> Result<(), String> {
        let name = self.name;
        if values.len() > MAX_LIST {
            return Err(format!("`{name}` has more than {MAX_LIST} values"));
        }
        let expected = match self.kind {
            Kind::List(kind) => *kind,
            _ => Kind::Any,
        };
        let found = values.iter().map(Value::kind);
        for found in found {
            match found {
                None => return Err(format!("`{name}` has a hole")),
                Some(Kind::List(_)) => return Err(format!("`{name}` has a list in it")),
                Some(found) if !expected.takes(found) => {
                    return Err(format!("`{name}` must only have: {expected}, not: {found}"));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}

/// Finds the line of the script that calls a function. It takes a moment, so only
/// what needs it asks.
pub type Line<'a> = &'a dyn Fn() -> Option<usize>;

type Logic<C> = Box<dyn Fn(&mut C, &[Value], Line) -> Result<Vec<Value>, String> + Send + Sync>;

/// The functions that some scripts can call. `C` is what the functions work on,
/// such as the world, so scripts for something else get other functions.
pub struct Functions<C> {
    /// Sorted by name, so the order modules register in changes nothing.
    described: Vec<Function>,
    /// In the same order.
    logic: Vec<Logic<C>>,
}

impl<C> Default for Functions<C> {
    fn default() -> Self {
        Self {
            described: Vec::new(),
            logic: Vec::new(),
        }
    }
}

/// As a list, for tools and coding agents.
impl<C> Serialize for Functions<C> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.described.serialize(serializer)
    }
}

impl<C> Functions<C> {
    /// `logic` gets one valid value for each described input, and has to return
    /// one for each result. Its error ends the script's call.
    pub fn register(
        &mut self,
        function: Function,
        logic: impl Fn(&mut C, &[Value]) -> Result<Vec<Value>, String> + Send + Sync + 'static,
    ) -> Result<(), String> {
        self.register_with_line(function, move |context, inputs, _| logic(context, inputs))
    }

    /// Like [`Self::register`], for logic that needs to know where it is called.
    pub fn register_with_line(
        &mut self,
        function: Function,
        logic: impl Fn(&mut C, &[Value], Line) -> Result<Vec<Value>, String> + Send + Sync + 'static,
    ) -> Result<(), String> {
        let name = function.name;
        if let Some(problem) = problem(&function) {
            return Err(format!("the function `{name}` can't be added: {problem}"));
        }
        match self.position(name) {
            Ok(_) => Err(format!("there already is a function `{name}`")),
            Err(place) => {
                self.described.insert(place, function);
                self.logic.insert(place, Box::new(logic));
                Ok(())
            }
        }
    }

    /// What a script needs to call these functions on `context`.
    pub fn on<'a>(&'a self, context: &'a mut C) -> impl Engine + 'a {
        On {
            functions: self,
            context,
        }
    }

    /// All of them, sorted by name.
    pub fn list(&self) -> &[Function] {
        &self.described
    }

    /// Documentation in Markdown. `example` returns what to show below the
    /// function with this name, because an example needs a certain language.
    pub fn to_markdown(&self, example: impl Fn(&str) -> String) -> String {
        let functions = self.described.iter();
        functions
            .map(|function| function.to_markdown() + &example(function.name))
            .collect()
    }

    fn position(&self, name: &str) -> Result<usize, usize> {
        self.described.binary_search_by(|f| f.name.cmp(name))
    }
}

/// The engine, as a language sees it while a script runs.
pub trait Engine {
    /// All that the script can call.
    fn functions(&self) -> &[Function];

    /// Checks the inputs, so a language only has to turn its values into plain
    /// ones. Inputs that the script left out at the end can be missing. An error
    /// is a mistake of the script, at the line that called the function.
    fn call(&mut self, name: &str, inputs: &[Value], line: Line) -> Result<Vec<Value>, String>;
}

struct On<'a, C> {
    functions: &'a Functions<C>,
    context: &'a mut C,
}

impl<C> Engine for On<'_, C> {
    fn functions(&self) -> &[Function] {
        &self.functions.described
    }

    fn call(&mut self, name: &str, inputs: &[Value], line: Line) -> Result<Vec<Value>, String> {
        let place = self.functions.position(name);
        let place = place.map_err(|_| "the engine has no function with this name".to_string())?;
        let function = &self.functions.described[place];

        let expected = function.inputs.len();
        if inputs.len() > expected {
            let given = inputs.len();
            return Err(format!("`{name}` takes {expected} inputs, not {given}"));
        }
        let mut inputs = inputs.to_vec();
        inputs.resize(expected, Value::Nothing);
        check(&function.inputs, &inputs).map_err(|why| format!("`{name}`: {why}"))?;

        let results = self.functions.logic[place](self.context, &inputs, line)
            .map_err(|why| format!("`{name}`: {why}"))?;
        let wrong = |why| format!("`{name}` broke its own description: {why}");
        if results.len() != function.results.len() {
            return Err(wrong("the number of results".into()));
        }
        check(&function.results, &results).map_err(wrong)?;
        Ok(results)
    }
}

fn check(parameters: &[Parameter], values: &[Value]) -> Result<(), String> {
    let mut pairs = parameters.iter().zip(values);
    pairs.try_for_each(|(parameter, value)| parameter.check(value))
}

/// Why a function can't be registered as described.
fn problem(function: &Function) -> Option<String> {
    if !is_name(function.name) {
        return Some("its name needs small letters, digits and `_`".into());
    }
    if function.description.is_empty() {
        return Some("it has no description".into());
    }
    for list in [&function.inputs, &function.results] {
        for (i, Parameter { name, .. }) in list.iter().enumerate() {
            if !is_name(name) {
                return Some(format!("`{name}` needs small letters, digits and `_`"));
            }
            if list[..i].iter().any(|other| other.name == *name) {
                return Some(format!("it has two `{name}`"));
            }
        }
    }
    None
}

fn is_name(name: &str) -> bool {
    let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(valid)
}

impl Function {
    fn to_markdown(&self) -> String {
        let mut text = format!("## {}\n\n`{self}`\n\n{}\n", self.name, self.description);
        for (title, list) in [("Input", &self.inputs), ("Result", &self.results)] {
            if list.is_empty() {
                continue;
            }
            text += &format!("\n| {title} | Value | Description |\n| --- | --- | --- |\n");
            for parameter in list {
                let Parameter {
                    name,
                    kind,
                    description,
                    ..
                } = parameter;
                let optional = if parameter.optional { ", optional" } else { "" };
                text += &format!("| `{name}` | {kind}{optional} | {description} |\n");
            }
        }
        text + "\n"
    }
}

/// `name(input, optional?) -> result`, in no particular language.
impl fmt::Display for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |parameters: &[Parameter]| {
            let mark = |p: &Parameter| format!("{}{}", p.name, if p.optional { "?" } else { "" });
            parameters.iter().map(mark).collect::<Vec<_>>().join(", ")
        };
        write!(f, "{}({})", self.name, list(&self.inputs))?;
        if !self.results.is_empty() {
            write!(f, " -> {}", list(&self.results))?;
        }
        Ok(())
    }
}
