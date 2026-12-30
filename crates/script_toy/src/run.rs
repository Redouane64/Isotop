// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::parse::{Function, OUTSIDE, Statement, Word, failed};
use script_api::{Engine, Fault, Limits, Problem, Program, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many functions can wait for each other.
const MAX_DEPTH: usize = 50;
/// What a variable takes besides its text, roughly.
const VARIABLE_BYTES: usize = 100;

pub struct Running {
    functions: HashMap<String, Arc<Function>>,
    variables: HashMap<String, Value>,
    limits: Limits,
}

/// One call from the engine.
struct Call<'a> {
    engine: &'a mut dyn Engine,
    start: Instant,
    depth: usize,
}

impl Running {
    pub fn new(functions: HashMap<String, Function>, limits: Limits) -> Self {
        let functions = functions.into_iter().map(|(name, f)| (name, Arc::new(f)));
        Self {
            functions: functions.collect(),
            variables: HashMap::new(),
            limits,
        }
    }

    /// Runs the lines outside every function.
    pub fn load(&mut self, engine: &mut dyn Engine) -> Result<Vec<Value>, Fault> {
        let outside = self.functions[OUTSIDE].clone();
        self.start(&outside, &[], engine)
    }

    fn start(
        &mut self,
        function: &Function,
        inputs: &[Value],
        engine: &mut dyn Engine,
    ) -> Result<Vec<Value>, Fault> {
        let mut call = Call {
            engine,
            start: Instant::now(),
            depth: 0,
        };
        let line = function.lines.first().map_or(1, |(line, _)| *line);
        self.run(line, function, inputs.to_vec(), &mut call)
    }

    /// `line` is where the call is.
    fn run(
        &mut self,
        line: usize,
        function: &Function,
        inputs: Vec<Value>,
        call: &mut Call,
    ) -> Result<Vec<Value>, Fault> {
        if inputs.len() > function.inputs.len() {
            return Err(failed(line, "too many inputs"));
        }
        if call.depth == MAX_DEPTH {
            return Err(failed(line, "too many functions wait for each other"));
        }
        call.depth += 1;
        let missing = std::iter::repeat(Value::Nothing);
        self.set(line, &function.inputs, inputs.into_iter().chain(missing))?;

        let mut next = 0;
        while let Some((line, statement)) = function.lines.get(next) {
            let line = *line;
            if call.start.elapsed() > self.limits.time {
                return Err(at(line, Problem::TimeLimit));
            }
            next += 1;
            match statement {
                Statement::Again => next = 0,
                Statement::Fail(message) => return Err(failed(line, message)),
                Statement::Return(words) => {
                    call.depth -= 1;
                    return self.values(line, words);
                }
                Statement::Call {
                    results,
                    function,
                    inputs,
                } => {
                    let inputs = self.values(line, inputs)?;
                    let found = self.call_by_name(line, function, inputs, call)?;
                    if found.len() < results.len() {
                        return Err(failed(line, format!("{function} returns less")));
                    }
                    self.set(line, results, found)?;
                }
            }
        }
        call.depth -= 1;
        Ok(Vec::new())
    }

    fn call_by_name(
        &mut self,
        line: usize,
        name: &str,
        inputs: Vec<Value>,
        call: &mut Call,
    ) -> Result<Vec<Value>, Fault> {
        match name {
            "join" => return self.join(line, &inputs),
            "list" => return list(line, inputs),
            "item" => return item(line, &inputs),
            _ => {}
        }
        if let Some(function) = self.functions.get(name).cloned() {
            return self.run(line, &function, inputs, call);
        }
        if call.engine.functions().iter().all(|f| f.name != name) {
            return Err(failed(line, format!("there is no function {name}")));
        }
        let results = call.engine.call(name, &inputs, &|| Some(line));
        results.map_err(|why| failed(line, why))
    }

    fn join(&self, line: usize, inputs: &[Value]) -> Result<Vec<Value>, Fault> {
        let [Value::Text(a), Value::Text(b)] = inputs else {
            return Err(failed(line, "join takes two texts"));
        };
        if self.used() + a.len() + b.len() > self.limits.memory {
            return Err(at(line, Problem::MemoryLimit));
        }
        Ok(vec![Value::Text(format!("{a}{b}"))])
    }

    fn values(&self, line: usize, words: &[Word]) -> Result<Vec<Value>, Fault> {
        let mut used = self.used();
        let value = |word: &Word| {
            let value = match word {
                Word::Is(value) => value,
                Word::Variable(name) => match self.variables.get(name) {
                    Some(value) => value,
                    None => return Err(failed(line, format!("there is no variable {name}"))),
                },
            };
            used += text_bytes(value);
            if used > self.limits.memory {
                return Err(at(line, Problem::MemoryLimit));
            }
            Ok(value.clone())
        };
        words.iter().map(value).collect()
    }

    fn set(
        &mut self,
        line: usize,
        names: &[String],
        values: impl IntoIterator<Item = Value>,
    ) -> Result<(), Fault> {
        let pairs = names.iter().cloned().zip(values);
        self.variables.extend(pairs);
        if self.used() > self.limits.memory {
            return Err(at(line, Problem::MemoryLimit));
        }
        Ok(())
    }

    fn used(&self) -> usize {
        let variables = self.variables.iter();
        variables
            .map(|(name, value)| VARIABLE_BYTES + name.len() + text_bytes(value))
            .sum()
    }
}

impl Program for Running {
    fn defines(&self, function: &str) -> bool {
        function != OUTSIDE && self.functions.contains_key(function)
    }

    fn set_time_limit(&mut self, time: Duration) {
        self.limits.time = time;
    }

    fn call(
        &mut self,
        name: &str,
        inputs: &[Value],
        engine: &mut dyn Engine,
    ) -> Result<Vec<Value>, Fault> {
        let function = self.functions.get(name).filter(|_| name != OUTSIDE);
        let Some(function) = function.cloned() else {
            let problem = Problem::UnknownFunction(name.into());
            return Err(Fault {
                line: None,
                problem,
            });
        };
        self.start(&function, inputs, engine)
    }
}

fn list(line: usize, values: Vec<Value>) -> Result<Vec<Value>, Fault> {
    let refused = |value: &Value| matches!(value, Value::Nothing | Value::List(_));
    match values.iter().any(refused) {
        true => Err(failed(line, "list takes no lists, and not nothing")),
        false => Ok(vec![Value::List(values)]),
    }
}

fn item(line: usize, inputs: &[Value]) -> Result<Vec<Value>, Fault> {
    let [Value::List(values), Value::Number(number)] = inputs else {
        return Err(failed(line, "item takes a list and a number"));
    };
    let found = values.get((*number as usize).wrapping_sub(1)).cloned();
    Ok(vec![found.unwrap_or(Value::Nothing)])
}

fn text_bytes(value: &Value) -> usize {
    match value {
        Value::Text(text) => text.len(),
        Value::List(values) => {
            let bytes = |value| size_of::<Value>() + text_bytes(value);
            values.iter().map(bytes).sum()
        }
        _ => 0,
    }
}

fn at(line: usize, problem: Problem) -> Fault {
    Fault {
        line: Some(line),
        problem,
    }
}
