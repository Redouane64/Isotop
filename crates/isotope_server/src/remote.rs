// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Sends commands to a server that runs elsewhere.

mod conversation;

use conversation::{Conversation, Problem};
use modules::Registry;
use net_api::call::{Call, Line, call};
use net_api::{OnlineNetwork, SecureConnections};
use std::error::Error;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The server forgets a connection that is silent for twice as long.
const MAX_SILENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(5);

struct Options {
    server: String,
    password_file: Option<PathBuf>,
    /// Without one, they come from the standard input.
    command: Option<String>,
}

fn options(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut args = args.peekable();
    let needed = "--administer needs the address of a server";
    let server = args.next().filter(|server| !server.starts_with("--"));
    let server = server.ok_or(needed)?;
    let password_file = match args.next_if_eq("--password-file") {
        Some(name) => Some(args.next().ok_or(format!("{name} needs a file"))?.into()),
        None => None,
    };
    let command: Vec<String> = args.collect();
    if let Some(option) = command.first().filter(|first| first.starts_with("--")) {
        return Err(format!("unknown option {option:?} for --administer"));
    }
    let command = match &command[..] {
        [] => None,
        // A whole line in quotes.
        [line] => Some(line.clone()),
        words => Some(
            words
                .iter()
                .map(|w| quoted(w))
                .collect::<Vec<_>>()
                .join(" "),
        ),
    };
    Ok(Options {
        server,
        password_file,
        command,
    })
}

/// As `commands::line` reads it. The name of an input stays in front of the quotes.
fn quoted(word: &str) -> String {
    if !word.is_empty() && !word.contains(|c: char| c.is_whitespace() || c == '"') {
        return word.into();
    }
    let is_name = |name: &str| {
        name.chars()
            .all(|c| c.is_alphanumeric() || "_-".contains(c))
    };
    let named = word.split_once('=').filter(|(name, _)| is_name(name));
    let (name, text) = match named {
        Some((name, text)) => (format!("{name}="), text),
        None => (String::new(), word),
    };
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("{name}\"{text}\"")
}

/// It never comes as an argument, because other users of the computer can see those.
fn password(file: Option<&PathBuf>) -> Result<String, Box<dyn Error>> {
    match file {
        Some(path) => {
            let text = std::fs::read_to_string(path);
            let text = text.map_err(|error| {
                format!("cannot read the password in {}: {error}", path.display())
            })?;
            Ok(text.lines().next().unwrap_or_default().into())
        }
        None if io::stdin().is_terminal() => {
            Ok(rpassword::prompt_password("Password for administration: ")?)
        }
        None => Err(
            "nobody can type the password here. Put it in a file, and its name \
                     after --password-file"
                .into(),
        ),
    }
}

/// The names in an answer are from strangers, and must not control the terminal.
fn printable(answer: &str) -> String {
    let is_harmless = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    answer.chars().filter(is_harmless).collect()
}

fn ask(conversation: &mut Conversation, start: Instant, order: &str) -> Result<String, Problem> {
    conversation.order(start.elapsed(), order)?;
    loop {
        if let Some(answer) = conversation.update(start.elapsed())? {
            return Ok(answer);
        }
        std::thread::sleep(PAUSE);
    }
}

/// `args` are those after `--administer`. Known servers are in `user_folder`.
pub fn run(
    args: impl Iterator<Item = String>,
    mut registry: Registry,
    user_folder: Option<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    let options = options(args)?;
    let OnlineNetwork(network) = registry.take()?;
    let SecureConnections(secure) = registry.take()?;
    let connect = || {
        let wanted = Call {
            server: &options.server,
            port: game_shared::DEFAULT_PORT,
            folder: user_folder.as_deref(),
            must_be_known: true,
        };
        call(&*network, &*secure, wanted)
    };
    let line = connect()?;
    let password = password(options.password_file.as_ref())?;
    let talk = |Line {
                    transport, address, ..
                }| { Conversation::new(transport, address, password.clone()) };
    let start = Instant::now();
    let mut conversation = talk(line)?;
    let mut out = io::stdout();
    if let Some(command) = &options.command {
        let answer = ask(&mut conversation, start, command)?;
        return Ok(writeln!(out, "{}", printable(&answer))?);
    }
    let input = io::stdin();
    let is_typed = input.is_terminal();
    let mut used = Instant::now();
    let mut lines = input.lock().lines();
    loop {
        if is_typed {
            write!(out, "> ")?;
            out.flush()?;
        }
        let Some(line) = lines.next().transpose()? else {
            return Ok(());
        };
        let command = line.trim();
        if command.is_empty() {
            continue;
        }
        if used.elapsed() > MAX_SILENCE {
            conversation = talk(connect()?)?;
        }
        let answer = ask(&mut conversation, start, command)?;
        used = Instant::now();
        writeln!(out, "{}", printable(&answer))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(words: &[&str]) -> Option<String> {
        let args = ["host"].iter().chain(words);
        options(args.map(|word| word.to_string())).unwrap().command
    }

    #[test]
    fn words_become_a_line_that_the_console_reads() {
        assert_eq!(command(&[]), None);
        assert_eq!(command(&["kick 1"]).unwrap(), "kick 1");
        let words = ["ban", "a b", "", r#"reason=say "\""#, "x y=z w", "c=d"];
        let line = r#"ban "a b" "" reason="say \"\\\"" "x y=z w" c=d"#;
        assert_eq!(command(&words).unwrap(), line);
        assert_eq!(
            command(&["--password-file", "f", "status"]).unwrap(),
            "status"
        );
    }

    #[test]
    fn answers_cannot_control_the_terminal() {
        assert_eq!(printable("a\x1b[2Jb\n\tc\r\u{9b}"), "a[2Jb\n\tc");
    }
}
