// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the restricted process for scripts tells the game. Somebody else may control it.

use crate::{Shape, Target};
use glam::Vec3;
use script_api::{Fault, Problem, Value};
use script_process::message::Answer;
use std::time::Duration;
use world::{EntityId, PlayerId};

pub const ANSWER: Target = Target {
    name: "restricted_script",
    readers: &["script_process::message::Answer::decode"],
    shape: Shape::Packet,
    seeds: || answers().iter().map(Answer::encode).collect(),
    max_len: 4 << 10,
    max_memory: 1 << 20,
    max_time: Duration::from_secs(5),
    run: |input| {
        let Some(answer) = Answer::decode(input) else {
            return false;
        };
        // Comparing the bytes also works for numbers that are none.
        assert_eq!(answer.encode(), input);
        true
    },
};

fn answers() -> Vec<Answer> {
    let values = vec![
        Value::Nothing,
        Value::Bool(true),
        Value::Number(-1.5),
        Value::Text("Grüße".into()),
        Value::Vector(Vec3::new(1.0, 2.0, 3.0)),
        Value::Entity(EntityId::from_bits(1 << 32 | 2)),
        Value::Player(PlayerId::from_bits(3)),
        Value::List(vec![Value::Number(1.0), Value::Text("a".into())]),
    ];
    let problems = [
        Problem::UnknownLanguage,
        Problem::TooLong,
        Problem::Failed("out of luck".into()),
        Problem::UnknownFunction("jump".into()),
        Problem::TimeLimit,
        Problem::MemoryLimit,
        Problem::Stopped,
    ];
    let faults = problems.map(|problem| Fault {
        line: Some(2),
        problem,
    });
    let mut answers = vec![
        Answer::Ready,
        Answer::Unrestricted("no filter".into()),
        Answer::Engine {
            function: "echo".into(),
            inputs: values.clone(),
        },
        Answer::Line(None),
        Answer::Line(Some(7)),
        Answer::Loaded(Ok(())),
        Answer::Called(Ok(values)),
        Answer::Defined(true),
    ];
    answers.extend(faults.map(|fault| Answer::Called(Err(fault))));
    answers
}
