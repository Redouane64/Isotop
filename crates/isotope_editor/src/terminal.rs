// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Asks the person at the terminal whether a command of an agent may run.

use crate::command_line::for_terminal;
use mcp::Question;
use std::cell::LazyCell;
use std::io::{self, BufRead, IsTerminal, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

/// How often to look whether a question is over.
const CHECK: Duration = Duration::from_millis(200);
/// Of a line that an agent wrote, in columns.
const WIDTH: usize = 64;

/// Shows questions in the terminal of this program. Without one, there is nobody to
/// ask. Questions go to standard error, because a program may read the output.
pub fn person() -> impl FnMut(Question) {
    let is_there = io::stdin().is_terminal() && io::stderr().is_terminal();
    let asker = is_there.then(|| {
        let (asker, questions) = channel();
        thread::spawn(move || ask(&questions, read_lines, &mut io::stderr()));
        asker
    });
    move |question| {
        if let Some(asker) = &asker {
            // Without the thread, the question is dropped here.
            let _ = asker.send(question);
        }
    }
}

/// Reads nothing before the first question.
fn read_lines() -> Receiver<String> {
    let (sender, lines) = channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { return };
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    lines
}

/// Shows one question after another, and answers each with what the person writes.
/// Only the word with the number of the question allows anything, so what someone
/// wrote before they saw it can't.
pub fn ask(
    questions: &Receiver<Question>,
    lines: impl FnOnce() -> Receiver<String>,
    out: &mut dyn Write,
) {
    let lines = LazyCell::new(lines);
    for (number, question) in (1..).zip(questions) {
        // Nobody wrote these to answer this question.
        lines.try_iter().for_each(drop);
        let yes = format!("yes {number}");
        if write!(out, "{}", text(&question, &yes)).is_err() {
            return;
        }
        let end = loop {
            match lines.recv_timeout(CHECK) {
                Ok(line) if line.trim().is_empty() => {}
                Ok(line) => {
                    let is_allowed = line.trim() == yes;
                    if question.answer(is_allowed) {
                        break if is_allowed { "Allowed." } else { "Refused." };
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if !question.is_open() {
                break "Too late: the command did not run.";
            }
        };
        let _ = writeln!(out, "{end}");
    }
}

/// Every line that an agent wrote starts with a bar, so that none looks like one of
/// this program.
fn text(question: &Question, yes: &str) -> String {
    let mut text = format!(
        "\nAn agent wants to run {}, which can't be undone. What it does:\n{}\n",
        question.command, question.description
    );
    if !question.input.is_empty() {
        text += "The agent wrote this input:\n";
    }
    for line in &question.input {
        let mut column = WIDTH;
        for c in line.chars() {
            if column >= WIDTH {
                text += if text.ends_with('\n') {
                    "  | "
                } else {
                    "\n  | "
                };
                column = 0;
            }
            text.push(c);
            // Other letters can be twice as wide.
            column += if c.is_ascii() { 1 } else { 2 };
        }
        text.push('\n');
    }
    let seconds = question.left().as_secs();
    text += &format!(
        "To allow it, write \"{yes}\" and press Enter. Anything else refuses it, and so \
         do {seconds} seconds without an answer.\n"
    );
    for_terminal(&text)
}
