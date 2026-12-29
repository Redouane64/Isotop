// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a module that offers functions to scripts can rely on.

use script_api::{Engine, Function, Functions, Kind, Parameter, Value};

fn heal() -> Function {
    Function {
        name: "heal",
        description: "Gives a player health.",
        inputs: vec![
            Parameter::new("player", Kind::Text, "Who gets it"),
            Parameter::new("amount", Kind::Number, "100 if left out").optional(),
        ],
        results: vec![Parameter::new("health", Kind::Number, "What the player has now").optional()],
    }
}

/// Returns `results`, and keeps the inputs of the last call.
fn returning(results: Vec<Value>) -> Functions<Vec<Value>> {
    let mut functions = Functions::default();
    let logic = move |last: &mut Vec<Value>, inputs: &[Value]| {
        *last = inputs.to_vec();
        Ok(results.clone())
    };
    functions.register(heal(), logic).unwrap();
    functions
}

#[test]
fn inputs_are_checked_before_the_engine_gets_them() {
    let functions = returning(vec![Value::Nothing]);
    let mut last = Vec::new();
    let mut engine = functions.on(&mut last);
    let ada = || Value::Text("Ada".into());
    let refused = [
        (vec![], "`heal`: `player` is missing, it must be: text"),
        (
            vec![Value::Nothing],
            "`heal`: `player` is missing, it must be: text",
        ),
        (
            vec![Value::Bool(true)],
            "`heal`: `player` must be: text, not: yes or no",
        ),
        (
            vec![ada(), Value::Number(f64::NAN)],
            "`heal`: `amount` is not a finite number",
        ),
        (
            vec![ada(), Value::Number(1.0), Value::Nothing],
            "`heal` takes 2 inputs, not 3",
        ),
    ];
    for (inputs, expected) in refused {
        assert_eq!(engine.call("heal", &inputs).unwrap_err(), expected);
    }
    assert!(engine.call("kill", &[]).is_err());

    assert_eq!(engine.call("heal", &[ada()]), Ok(vec![Value::Nothing]));
    drop(engine);
    // What was left out is there as nothing.
    assert_eq!(last, [ada(), Value::Nothing]);
}

#[test]
fn results_that_break_the_description_are_an_error() {
    for results in [
        vec![],
        vec![Value::Bool(true)],
        vec![Value::Number(f64::INFINITY)],
        vec![Value::Number(1.0), Value::Number(1.0)],
    ] {
        let functions = returning(results);
        let mut last = Vec::new();
        let result = functions
            .on(&mut last)
            .call("heal", &[Value::Text("Ada".into())]);
        let error = result.unwrap_err();
        assert!(
            error.starts_with("`heal` broke its own description"),
            "{error}"
        );
    }
}

#[test]
fn a_function_needs_a_new_name_and_a_description() {
    let twice = Parameter::new("a", Kind::Bool, "");
    let bad = [
        (heal(), "there already is"),
        (
            Function {
                name: "Heal",
                ..heal()
            },
            "small letters",
        ),
        (Function { name: "", ..heal() }, "small letters"),
        (
            Function {
                name: "a",
                description: "",
                ..heal()
            },
            "no description",
        ),
        (
            Function {
                name: "b",
                inputs: vec![twice.clone(), twice],
                ..heal()
            },
            "two `a`",
        ),
    ];
    let mut functions = returning(vec![]);
    for (function, expected) in bad {
        let error = functions.register(function, |_, _| Ok(vec![])).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn the_list_can_be_exported() {
    let mut functions = returning(vec![]);
    let first = Function {
        name: "alarm",
        description: "Starts the alarm.",
        inputs: vec![],
        results: vec![],
    };
    functions.register(first, |_, _| Ok(vec![])).unwrap();

    let json = serde_json::to_value(&functions).unwrap();
    assert_eq!(json[0]["name"], "alarm");
    assert_eq!(
        json[1],
        serde_json::json!({
            "name": "heal",
            "description": "Gives a player health.",
            "inputs": [
                { "name": "player", "kind": "text", "optional": false, "description": "Who gets it" },
                { "name": "amount", "kind": "number", "optional": true, "description": "100 if left out" },
            ],
            "results": [
                { "name": "health", "kind": "number", "optional": true, "description": "What the player has now" },
            ],
        })
    );

    let expected = "\
## alarm

`alarm()`

Starts the alarm.

## heal

`heal(player, amount?) -> health?`

Gives a player health.

| Input | Value | Description |
| --- | --- | --- |
| `player` | text | Who gets it |
| `amount` | number, optional | 100 if left out |

| Result | Value | Description |
| --- | --- | --- |
| `health` | number, optional | What the player has now |

";
    assert_eq!(functions.to_markdown(), expected);
}
