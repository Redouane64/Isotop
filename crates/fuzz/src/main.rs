// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::error::Error;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const HELP: &str = "\
fuzz [SECONDS [TARGET...]]

  SECONDS  how long to run each target (default 60)
  TARGET   which ones to run (default all)";

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let seconds = match args.next().map(|a| a.parse()) {
        None => 60,
        Some(Ok(seconds)) => seconds,
        Some(Err(_)) => {
            println!("{HELP}\n\nTargets:");
            for target in fuzz::TARGETS {
                println!("  {}", target.name);
            }
            return Ok(());
        }
    };
    let names: Vec<String> = args.collect();
    let targets: Vec<_> = fuzz::TARGETS
        .iter()
        .filter(|t| names.is_empty() || names.iter().any(|n| n == t.name))
        .collect();
    if targets.len() != fuzz::TARGETS.len() && targets.len() != names.len() {
        return Err("there is no such target; see `fuzz help`".into());
    }
    // Different every time, so that every night tries something new.
    let seed = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos() as u64;
    let failures = fuzz::run_all(&targets, Duration::from_secs(seconds), seed);
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n").into())
    }
}
