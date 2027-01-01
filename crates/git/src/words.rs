// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Explains what git says when it fails.

use crate::Problem;

pub fn not_installed() -> Problem {
    Problem::new(
        "git is not installed",
        "install it from git-scm.com. Then `git --version` works in a terminal",
    )
}

pub fn explain(said: &str) -> Problem {
    // macOS has a program that only says how to install git.
    if said.contains("xcode-select") || said.contains("xcrun: error") {
        return not_installed();
    }
    let has = |words: &[&str]| words.iter().any(|words| said.contains(words));
    if has(&["terminal prompts disabled", "Authentication failed"]) {
        return Problem::new(
            "there is no such repository, or you have no access to it",
            "check the address. If the repository is private, log in with git first",
        );
    }
    if has(&["ut of memory", "Cannot allocate memory"]) {
        return Problem::new(
            "git needs too much memory for the repository",
            "ask its author to remove huge files from it, or use another repository",
        );
    }
    let fix = if has(&["Host key verification failed"]) {
        "connect to this computer once with ssh in a terminal, and accept its key"
    } else if has(&["ssh: not found", "cannot run ssh"]) {
        "install ssh, or use an address that starts with https://"
    } else if has(&["does not appear to be a git repository"]) {
        "check the address. For a folder in the home of a user of an SSH server, \
         write it like ssh://git@host/~/path"
    } else if has(&["Permission denied (", "correct access rights"]) {
        "check the address, and that you have access to the repository"
    } else {
        "check the address and your network connection, and that `git ls-remote` \
         works with this address in a terminal"
    };
    Problem::new(format!("git failed: {}", main_line(said)), fix)
}

/// The line that says most, made safe to show.
fn main_line(said: &str) -> String {
    let lines: Vec<&str> = said
        .split(['\n', '\r'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let last = lines.iter().rposition(|line| line.starts_with("fatal: "));
    let line = match last {
        // Git says this after ssh or the other computer has said why.
        Some(at) if at > 0 && lines[at].contains("Could not read from remote") => lines[at - 1],
        Some(at) => lines[at],
        None => lines.last().copied().unwrap_or("it didn't say why"),
    };
    let line = line.strip_prefix("fatal: ").unwrap_or(line);
    let line = without_users(line);
    let mut short: String = line.chars().filter(|c| !c.is_control()).take(200).collect();
    if short.len() < line.len() && short.chars().count() == 200 {
        short.push_str("...");
    }
    short
}

/// Settings of the person can add a name or a password to an address.
fn without_users(line: &str) -> String {
    let mut parts = line.split("://");
    let mut clean = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let end = part.find(['/', ' ', '\'']).unwrap_or(part.len());
        let start = part[..end].rfind('@').map_or(0, |at| at + 1);
        clean.extend(["://", &part[start..]]);
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_that_says_most_is_found() {
        let ssh = "git@example.com: Permission denied (publickey).\n\
            fatal: Could not read from remote repository.\n\n\
            Please make sure you have the correct access rights\nand the repository exists.\n";
        let long = "a".repeat(300);
        let short = format!("{}...", "a".repeat(200));
        for (said, expected) in [
            (ssh, "git@example.com: Permission denied (publickey)."),
            (
                "warning: a\nfatal: unable to access 'https://ada:secret@example.com/a/': no\x1b[1m\n",
                "unable to access 'https://example.com/a/': no[1m",
            ),
            ("one\rtwo\n\n", "two"),
            ("", "it didn't say why"),
            (
                "fatal: Could not read from remote repository.",
                "Could not read from remote repository.",
            ),
            (&long, &short),
        ] {
            assert_eq!(main_line(said), expected);
        }
    }

    #[test]
    fn common_failures_have_their_own_fix() {
        for (said, expected) in [
            (
                "fatal: could not read Username for 'https://a': terminal prompts disabled",
                "log in with git",
            ),
            (
                "Host key verification failed.\nfatal: Could not read from remote repository.",
                "accept its key",
            ),
            (
                "ssh -oBatchMode=yes: 1: ssh: not found\nfatal: Could not read from remote repository.",
                "install ssh",
            ),
            (
                "fatal: 'a' does not appear to be a git repository\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.",
                "ssh://git@host/~/path",
            ),
            (
                "xcode-select: note: No developer tools were found",
                "git-scm.com",
            ),
            (
                "fatal: unable to access 'https://a/': Could not resolve host: a",
                "network connection",
            ),
        ] {
            assert!(explain(said).fix.contains(expected), "{said}");
        }
    }
}
