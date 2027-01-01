// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use script_api::Languages;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use view_scripts::{Times, ViewScripts};

/// Far more than any script here needs, even on a busy computer.
pub const LONG: Times = Times {
    step: Duration::from_secs(20),
    call: Duration::from_secs(20),
};

/// These scripts, called `0.luau`, `1.luau` and so on, and what is wrong with them.
pub fn with_errors(sources: &[&str], times: Times) -> (ViewScripts, Vec<String>) {
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let files = sources.iter().enumerate();
    let files = files.map(|(i, source)| (format!("{i}.luau"), source.to_string()));
    let (scripts, errors) = ViewScripts::new(files.collect(), registry.slot::<Languages>(), times);
    (scripts, errors.iter().map(|e| e.to_string()).collect())
}

pub fn scripts(sources: &[&str]) -> ViewScripts {
    let (scripts, errors) = with_errors(sources, LONG);
    assert!(errors.is_empty(), "{errors:?}");
    scripts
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
