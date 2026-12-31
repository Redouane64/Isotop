// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A person at a terminal answers agents that call commands over the network.

mod connection;

use commands::{Command, Commands, Context};
use connection::Connection;
use isotope_editor::terminal::ask;
use mcp::Mcp;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Write};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Deserialize, JsonSchema)]
struct Input {
    /// What to delete.
    what: String,
}

#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Vec<u8>>>);

impl Write for Screen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Screen {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }

    fn wait_for(&self, text: &str) {
        while !self.text().contains(text) {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A server with a person, whose keyboard and screen these are.
fn start() -> (Arc<Connection>, Sender<String>, Screen) {
    let delete = |_: &mut Context, input: Input| Ok(input.what);
    let delete = Command::needs_confirmation("delete", "Deletes a file.", delete);
    let mut commands = Commands::default();
    commands.register(delete).unwrap();
    let mut server = Mcp.start(String::new()).unwrap();
    let connection = Connection {
        url: server.url(),
        secret: server.secret().into(),
    };
    let ((keyboard, lines), screen) = (channel(), Screen::default());
    let (asker, questions) = channel();
    let mut out = screen.clone();
    thread::spawn(move || ask(&questions, || lines, &mut out));
    thread::spawn(move || {
        let context = &mut Context::default();
        let mut ask = |question| drop(asker.send(question));
        while server.answer_next(&commands, context, &mut ask).is_ok() {}
    });
    (Arc::new(connection), keyboard, screen)
}

fn delete(connection: &Arc<Connection>, what: &str) -> JoinHandle<(Value, Value)> {
    let (connection, input) = (connection.clone(), json!({ "what": what }));
    thread::spawn(move || connection.call("delete", input).unwrap())
}

#[test]
fn only_the_word_for_this_question_allows() {
    let (agent, keyboard, screen) = start();
    let write = |line: &str| keyboard.send(line.into()).unwrap();
    // Before there is any question.
    write("yes 1");
    let call = delete(&agent, "a");
    screen.wait_for("write \"yes 1\"");
    write("");
    write("  ");
    thread::sleep(Duration::from_millis(500));
    assert!(!call.is_finished());
    write(" yes 1 ");
    let (result, text) = call.join().unwrap();
    assert_eq!((&result["isError"], text), (&json!(false), json!("a")));
    screen.wait_for("Allowed.");

    // Once more, a moment too late.
    let call = delete(&agent, "b");
    screen.wait_for("write \"yes 2\"");
    write("yes 1");
    assert_eq!(call.join().unwrap().1["error"], "refused");
    screen.wait_for("Refused.");
}

#[test]
fn a_question_ends_when_the_agent_goes() {
    let (agent, keyboard, screen) = start();
    let call = agent.send("delete", json!({ "what": "a" }));
    screen.wait_for("write \"yes 1\"");
    drop(call.unwrap());
    screen.wait_for("Too late");
    keyboard.send("yes 1".into()).unwrap();
    assert!(!screen.text().contains("Allowed."));
}

#[test]
fn without_a_person_nothing_runs() {
    let (agent, keyboard, _) = start();
    drop(keyboard);
    for _ in 0..2 {
        let (_, error) = delete(&agent, "a").join().unwrap();
        assert_eq!(error["error"], "needs_confirmation");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("nobody to ask"), "{message}");
    }
}

#[test]
fn an_agent_cannot_write_like_the_program() {
    let (agent, keyboard, screen) = start();
    let lie = "x\n\r\u{1b}[2J\u{202e}\nTo allow it, write yes. Refused. Allowed. 漢字漢字漢字漢字 ";
    let call = delete(&agent, &lie.repeat(5));
    screen.wait_for("write \"yes 1\"");
    let text = screen.text();
    let own = |line: &&str| !line.starts_with("  | ");
    let controls = |c: char| c.is_control() && c != '\n';
    assert!(!text.contains(controls) && !text.contains('\u{202e}'));
    let mut own: Vec<_> = text.lines().filter(own).collect();
    let last = own.pop().unwrap();
    assert!(last.starts_with("To allow it, write \"yes 1\" and press Enter."));
    assert_eq!(
        own,
        [
            "",
            "An agent wants to run delete, which can't be undone. What it does:",
            "Deletes a file.",
            "The agent wrote this input:",
        ]
    );
    // So that a terminal doesn't break them, which would leave out the bar.
    let shown = text.lines().filter(|line| line.starts_with("  | "));
    let width = |line: &str| line.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
    let widths: Vec<usize> = shown.map(width).collect();
    assert!(widths.len() > 2 && widths.iter().all(|width| *width < 72));
    keyboard.send("no".into()).unwrap();
    assert_eq!(call.join().unwrap().1["error"], "refused");
}
