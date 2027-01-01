// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

// Each test file uses other parts of it.
#![allow(dead_code)]

use item_scripts::{Input, ItemScripts, ItemState, Outcome, Times};
use script_api::Languages;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Far more than any script here needs, even on a busy computer.
pub const LONG: Times = Times {
    step: Duration::from_secs(20),
    call: Duration::from_secs(20),
    load: Duration::from_secs(20),
};

/// In the order of their bits.
pub const ACTIONS: [&str; 4] = ["light", "fire", "reload", "wave"];

/// These scripts, by the names of their items, and what is wrong with them.
pub fn with_errors(sources: &[(&str, &str)], times: Times) -> (ItemScripts, Vec<String>) {
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let files = sources.iter();
    let files = files.map(|(item, source)| (format!("{item}.luau"), source.to_string()));
    let languages = registry.slot::<Languages>();
    let (scripts, errors) = ItemScripts::new(
        files.collect(),
        languages,
        &ACTIONS.map(String::from),
        times,
    );
    (scripts, errors.iter().map(|e| e.to_string()).collect())
}

pub fn scripts(sources: &[(&str, &str)]) -> ItemScripts {
    let (scripts, errors) = with_errors(sources, LONG);
    assert!(errors.is_empty(), "{errors:?}");
    scripts
}

/// The bits of these actions.
pub fn keys(actions: &[&str]) -> u16 {
    let bit = |name: &&str| 1 << ACTIONS.iter().position(|a| a == name).unwrap();
    actions.iter().map(bit).sum()
}

/// The next command, one tick after the last.
pub fn step(
    scripts: &mut ItemScripts,
    item: &str,
    state: &mut ItemState,
    actions: &[&str],
) -> Outcome {
    let input = Input {
        tick: state.tick.wrapping_add(1),
        held: keys(actions),
        hands_free: true,
    };
    scripts.step(item, state, input)
}

/// One of the numbers that a script keeps.
pub fn value(scripts: &ItemScripts, item: &str, state: &ItemState, name: &str) -> f32 {
    let mut names = scripts.state_names(item).iter();
    state.values[names.position(|other| other == name).unwrap()]
}

/// The example in the guide with this number, counted from 0.
pub fn from_guide(number: usize) -> String {
    let guide = include_str!("../../../../docs/item-scripts.md").replace("\r\n", "\n");
    let code = guide.split("```luau\n").nth(number + 1).unwrap();
    code.split("```").next().unwrap().into()
}

#[derive(Clone, Default)]
struct Written(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Written {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs this and returns the log.
pub fn logged(run: impl FnOnce()) -> String {
    let written = Written::default();
    let writer = written.clone();
    let log = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    // With only one log, a line that another test writes first stays out of it for good.
    let _other = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    tracing::subscriber::with_default(log, run);
    String::from_utf8(written.0.lock().unwrap().clone()).unwrap()
}
