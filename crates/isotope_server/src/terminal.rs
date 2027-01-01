// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that someone types into the terminal of the server.

use game_shared::protocol::MAX_ORDER;
use std::io::{self, BufRead, Read, Write};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::Builder;

/// More have to wait.
const MAX_WAITING: usize = 16;

/// A line, or what is wrong with it.
pub type Line = Result<String, &'static str>;

/// Reads the standard input in a thread of its own, for as long as there is any. A service
/// has none.
pub fn listen() -> Receiver<Line> {
    // A program in the background that reads from a terminal is stopped by the system,
    // unless it ignores this.
    #[cfg(unix)]
    // SAFETY: no function of ours is called, and no other thread changes this signal.
    unsafe {
        libc::signal(libc::SIGTTIN, libc::SIG_IGN);
    }
    let (send, lines) = sync_channel(MAX_WAITING);
    let thread = Builder::new().name("terminal".into());
    let thread = thread.spawn(move || {
        // If it fails, the server goes on without.
        let _ = read(io::stdin().lock(), &send);
    });
    if let Err(error) = thread {
        tracing::warn!(%error, "the server takes no commands from its terminal");
    }
    lines
}

/// Calls this when the system asks the program to end, also with Ctrl+C. Signals that
/// whoever started it wants to be ignored stay so, as `nohup` does it for the end of the
/// terminal.
pub fn on_stop(stop: impl FnMut() + Send + 'static) -> Result<(), ctrlc::Error> {
    #[cfg(unix)]
    // SAFETY: none of them has a handler of ours yet, and no other thread changes them.
    let ignored = [libc::SIGHUP, libc::SIGINT].map(|signal| unsafe {
        let before = libc::signal(signal, libc::SIG_IGN);
        libc::signal(signal, before);
        (signal, before == libc::SIG_IGN)
    });
    ctrlc::set_handler(stop)?;
    #[cfg(unix)]
    for (signal, _) in ignored.into_iter().filter(|(_, is_ignored)| *is_ignored) {
        // SAFETY: as above.
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
    Ok(())
}

fn read(mut input: impl BufRead, send: &SyncSender<Line>) -> io::Result<()> {
    loop {
        let mut line = Vec::new();
        let max = MAX_ORDER as u64 + 1;
        if input.by_ref().take(max).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let line = match line.len() as u64 == max && !line.ends_with(b"\n") {
            true => {
                input.skip_until(b'\n')?;
                Err("this line is too long")
            }
            false => Ok(String::from_utf8_lossy(&line).trim().into()),
        };
        // Nobody listens any more once the server stops.
        if line != Ok(String::new()) && send.send(line).is_err() {
            return Ok(());
        }
    }
}

/// Nobody may be there to read it.
pub fn say(answer: &str) {
    let _ = writeln!(io::stdout(), "{}", printable(answer));
}

/// Some texts are from strangers, and must not control the terminal.
pub fn printable(answer: &str) -> String {
    let is_harmless = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    answer.chars().filter(is_harmless).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_refused_and_the_next_one_counts() {
        let longest = "a".repeat(MAX_ORDER);
        let input = format!("status\n\n{longest}\n{longest}a\n{longest}{longest}\r\n\u{1} say a");
        let (send, lines) = sync_channel(9);
        read(input.as_bytes(), &send).unwrap();
        let lines: Vec<Line> = lines.try_iter().collect();
        let too_long = Err("this line is too long");
        let last = Ok("\u{1} say a".into());
        assert_eq!(
            lines,
            [
                Ok("status".into()),
                Ok(longest),
                too_long.clone(),
                too_long,
                last
            ]
        );
    }

    #[test]
    fn answers_cannot_control_the_terminal() {
        assert_eq!(printable("a\x1b[2Jb\n\tc\r\u{9b}"), "a[2Jb\n\tc");
    }
}
