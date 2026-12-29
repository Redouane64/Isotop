// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use script_api::{Fault, Problem, Value};
use std::collections::HashMap;

/// The name of the lines outside every function, which no function can have.
pub const OUTSIDE: &str = "";

pub struct Function {
    pub inputs: Vec<String>,
    pub lines: Vec<(usize, Statement)>,
}

#[derive(Clone)]
pub enum Statement {
    Call {
        results: Vec<String>,
        function: String,
        inputs: Vec<Word>,
    },
    Return(Vec<Word>),
    Again,
    Fail(String),
}

#[derive(Clone)]
pub enum Word {
    Is(Value),
    Variable(String),
}

pub fn failed(line: usize, message: impl Into<String>) -> Fault {
    Fault {
        line: Some(line),
        problem: Problem::Failed(message.into()),
    }
}

pub fn parse(source: &str) -> Result<HashMap<String, Function>, Fault> {
    let mut functions = HashMap::new();
    let mut outside = Vec::new();
    // The function that the lines belong to now, and the line it starts at.
    let mut open: Option<(usize, String, Function)> = None;
    for (i, text) in source.lines().enumerate() {
        let line = i + 1;
        let words: Vec<&str> = text.split_whitespace().collect();
        match (words.as_slice(), &mut open) {
            ([], _) => {}
            ([first, ..], _) if first.starts_with('#') => {}
            (["function", name, inputs @ ..], None) => {
                let inputs = inputs.iter().map(|name| name.to_string()).collect();
                let lines = Vec::new();
                open = Some((line, name.to_string(), Function { inputs, lines }));
            }
            (["end"], Some(_)) => {
                let (_, name, function) = open.take().expect("one is open");
                functions.insert(name, function);
            }
            (_, Some((_, _, function))) => function.lines.push((line, statement(line, &words)?)),
            (_, None) => outside.push((line, statement(line, &words)?)),
        }
    }
    if let Some((line, name, _)) = open {
        return Err(failed(line, format!("the function {name} has no end")));
    }
    let outside = Function {
        inputs: Vec::new(),
        lines: outside,
    };
    functions.insert(OUTSIDE.into(), outside);
    Ok(functions)
}

fn statement(line: usize, words: &[&str]) -> Result<Statement, Fault> {
    let call = |results: &[&str], function: &str, inputs| {
        Ok(Statement::Call {
            results: results.iter().map(|name| name.to_string()).collect(),
            function: function.into(),
            inputs: values(line, inputs)?,
        })
    };
    match words {
        ["let", rest @ ..] => {
            let split = rest.iter().position(|word| *word == "=");
            match split.map(|at| (&rest[..at], &rest[at + 1..])) {
                Some((results @ [_, ..], [function, inputs @ ..])) => {
                    call(results, function, inputs)
                }
                _ => Err(failed(line, "expected: let RESULT = FUNCTION INPUT")),
            }
        }
        ["return", results @ ..] => Ok(Statement::Return(values(line, results)?)),
        ["again"] => Ok(Statement::Again),
        ["fail", message @ ..] => Ok(Statement::Fail(message.join(" "))),
        ["function" | "end" | "again", ..] => Err(failed(line, "this does not belong here")),
        [function, inputs @ ..] => call(&[], function, inputs),
        [] => unreachable!("empty lines are left out"),
    }
}

fn values(line: usize, words: &[&str]) -> Result<Vec<Word>, Fault> {
    words.iter().map(|word| value(line, word)).collect()
}

fn value(line: usize, word: &str) -> Result<Word, Fault> {
    let quoted = word.strip_prefix('"').map(|rest| rest.strip_suffix('"'));
    Ok(Word::Is(match word {
        "nothing" => Value::Nothing,
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => match (quoted, word.parse()) {
            (Some(Some(text)), _) => Value::Text(text.into()),
            (Some(None), _) => return Err(failed(line, "this text has no end")),
            (None, Ok(number)) => Value::Number(number),
            (None, Err(_)) => return Ok(Word::Variable(word.into())),
        },
    }))
}
