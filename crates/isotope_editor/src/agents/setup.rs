// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that tell a coding agent once how to start the [`helper`](super::helper).
//!
//! They are for people, on the command line and in the window. An agent that is connected
//! needs neither.

use commands::{Command, Error};
use outside_program::{Ended, Folder, Input, Limits, Output};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// What agents call the editor.
const NAME: &str = "isotope";
/// Makes this program the helper of an agent.
const AGENT: &str = "--agent";
/// For each time that `claude` runs.
const TIME_LIMIT: Duration = Duration::from_secs(30);
/// `claude mcp get` may try the server out, for at most this many milliseconds.
const TRY_OUT: &str = "5000";
const NOTE: &str = "If you connected Claude Code to the editor in some folder before, that \
                    connection still wins there: run `claude mcp remove --scope local isotope` \
                    in that folder to remove it.";

#[derive(Deserialize, JsonSchema)]
struct Nothing {}

#[derive(Serialize, JsonSchema)]
struct AgentSetup {
    /// The program that an agent must start.
    program: String,
    /// What to start it with.
    arguments: [&'static str; 1],
    /// What belongs into the settings file of an agent that keeps its MCP servers as JSON.
    settings: String,
    /// The line for a terminal that connects Claude Code, as connect-claude-code does.
    claude_code: String,
}

pub fn show_agent_setup() -> Command {
    Command::read_only(
        "show-agent-setup",
        "Shows how to connect a coding agent with the editor once, for all projects.",
        |_, _: Nothing| {
            let program = text(&this_program()?)?;
            let server = json!({ "command": program, "args": [AGENT] });
            let settings = json!({ "mcpServers": { NAME: server } });
            Ok(AgentSetup {
                settings: serde_json::to_string_pretty(&settings).map_err(Error::failed)?,
                claude_code: line_to_add(&program),
                arguments: [AGENT],
                program,
            })
        },
    )
}

/// The programs that are connected. Tests have their own.
pub struct Programs {
    /// This one.
    pub editor: PathBuf,
    /// `None` if it can't be found.
    pub claude: Option<PathBuf>,
}

impl Programs {
    pub fn installed() -> Result<Self, Error> {
        Ok(Self {
            editor: this_program()?,
            claude: find_claude(),
        })
    }
}

#[derive(Serialize, JsonSchema)]
struct Connected {
    /// The program that Claude Code starts from now on.
    program: String,
    /// The one that it started before, if that was another.
    replaced: Option<String>,
    /// What to do if Claude Code still uses an older connection.
    note: &'static str,
}

pub fn connect_claude_code(
    programs: impl Fn() -> Result<Programs, Error> + Send + Sync + 'static,
) -> Command {
    Command::read_only(
        "connect-claude-code",
        "Tells Claude Code once how to find the editor, for all projects. Run it again after \
         moving the editor.",
        move |_, _: Nothing| connect(&programs()?),
    )
}

fn connect(programs: &Programs) -> Result<Connected, Error> {
    let program = text(&programs.editor)?;
    let Some(claude) = &programs.claude else {
        return Err(failed(
            "Claude Code was not found on this computer",
            "install Claude Code and try again, or connect another agent with the settings \
             that `show-agent-setup` shows",
        ));
    };
    let claude = Claude {
        program: claude,
        folder: Folder::new("claude").map_err(Error::failed)?,
    };
    let old = match claude.entry()? {
        Entry::None => None,
        Entry::Editor { program: old, .. } if old == program => {
            return Ok(Connected {
                program,
                replaced: None,
                note: NOTE,
            });
        }
        Entry::Editor {
            program: old,
            is_plain: true,
        } => Some(old),
        Entry::Editor { .. } | Entry::Other => {
            return Err(failed(
                format!("Claude Code already has another MCP server called `{NAME}`"),
                format!(
                    "look at it with `claude mcp get {NAME}`. If you don't need it, run \
                     `claude mcp remove --scope user {NAME}` and try again"
                ),
            ));
        }
    };
    // Claude Code replaces nothing by itself.
    if old.is_some() {
        claude.must(&["mcp", "remove", "--scope", "user", NAME])?;
    }
    if let Err(error) = claude.add(&program) {
        if let Some(old) = &old
            && claude.add(old).is_err()
        {
            return Err(failed(
                format!("{error}. The connection that was there before is lost, too"),
                format!("run this in a terminal: {}", line_to_add(&program)),
            ));
        }
        return Err(error);
    }
    Ok(Connected {
        program,
        replaced: old,
        note: NOTE,
    })
}

/// What Claude Code knows under our name, for all folders of this person.
#[derive(Debug, PartialEq)]
enum Entry {
    None,
    /// An editor, perhaps one that has moved since.
    Editor {
        program: String,
        /// It has nothing that would be lost with it, such as variables.
        is_plain: bool,
    },
    Other,
}

impl Entry {
    /// Reads what `claude mcp get` says. If that changes one day, adding fails because
    /// there is an entry, and nothing is lost.
    fn read(said: &str) -> Self {
        let value = |name: &str| {
            let mut lines = said.lines();
            lines.find_map(|line| line.trim_start().strip_prefix(name)?.strip_prefix(": "))
        };
        if !value("Scope").is_some_and(|scope| scope.starts_with("User")) {
            return Self::None;
        }
        match (value("Command"), value("Args")) {
            (Some(program), Some(AGENT)) => Self::Editor {
                program: program.into(),
                is_plain: !said.lines().any(|line| line.trim() == "Environment:"),
            },
            _ => Self::Other,
        }
    }
}

struct Claude<'a> {
    program: &'a Path,
    /// Where it runs, so that no project adds servers of its own.
    folder: Folder,
}

impl Claude<'_> {
    fn entry(&self) -> Result<Entry, Error> {
        let (is_done, said) = self.run(&["mcp", "get", NAME])?;
        Ok(match is_done {
            true => Entry::read(&said),
            // There is none. After any other problem, adding says what it is.
            false => Entry::None,
        })
    }

    fn add(&self, editor: &str) -> Result<(), Error> {
        self.must(&["mcp", "add", "--scope", "user", NAME, "--", editor, AGENT])
    }

    fn must(&self, args: &[&str]) -> Result<(), Error> {
        let (is_done, said) = self.run(args)?;
        if is_done {
            return Ok(());
        }
        let mut lines = said.lines().map(str::trim);
        let reason = lines.find(|line| !line.is_empty()).unwrap_or("no reason");
        let reason: String = reason.chars().take(200).collect();
        Err(failed(
            format!("Claude Code refused to change its MCP servers: {reason}"),
            "check that `claude mcp list` works in a terminal, and try again",
        ))
    }

    /// Returns whether it succeeded, and what it said.
    fn run(&self, args: &[&str]) -> Result<(bool, String), Error> {
        // For a .cmd file, this quotes the arguments as `cmd` needs them, or fails.
        let mut command = std::process::Command::new(self.program);
        command
            .args(args)
            .env("NO_COLOR", "1")
            .env_remove("FORCE_COLOR")
            .env("MCP_TIMEOUT", TRY_OUT);
        let limits = Limits {
            time: TIME_LIMIT,
            folder_bytes: None,
            memory_bytes: None,
        };
        let (input, output) = (Input::Nothing, Output::WithErrors);
        let cancel = AtomicBool::new(false);
        let ran = outside_program::run(command, input, output, &self.folder, limits, &cancel);
        let fix = "check that `claude --version` works in a terminal";
        match ran {
            Ok((Ended::Itself(status), said)) => Ok((status.success(), said)),
            Ok(_) => Err(failed(
                format!("Claude Code was not done after {TIME_LIMIT:?}"),
                fix,
            )),
            Err(error) => Err(failed(
                format!("Claude Code can't be started: {error}"),
                fix,
            )),
        }
    }
}

/// Searches the folders of `PATH`, and those where its installers put it: an editor that
/// was not started from a terminal often has a short `PATH`.
fn find_claude() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<_> = std::env::split_paths(&path).collect();
    if let Some(home) = std::env::home_dir() {
        folders.extend([".local/bin", ".claude/local"].map(|folder| home.join(folder)));
    }
    if cfg!(target_os = "macos") {
        folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    // npm also puts a script for other shells there, without an ending.
    let names: &[&str] = match cfg!(windows) {
        true => &["claude.exe", "claude.cmd"],
        false => &["claude"],
    };
    find_in(&folders, names)
}

fn find_in(folders: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    // Others depend on the current folder, which can be a stranger's project.
    let folders = folders.iter().filter(|folder| folder.is_absolute());
    let mut files = folders.flat_map(|folder| names.iter().map(|name| folder.join(name)));
    files.find(|file| file.is_file())
}

fn this_program() -> Result<PathBuf, Error> {
    let path = std::env::current_exe().map_err(Error::failed)?;
    still_there(path)
}

/// Linux adds a word to the path of a running program whose file was replaced.
fn still_there(path: PathBuf) -> Result<PathBuf, Error> {
    if path.is_file() {
        return Ok(path);
    }
    let new = path
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"));
    let new = new.map(PathBuf::from).filter(|path| path.is_file());
    new.ok_or_else(|| {
        failed(
            "the file of this program was moved or removed",
            "close it, start it from its new place and try again",
        )
    })
}

fn text(path: &Path) -> Result<String, Error> {
    let fix = "move the editor to a folder with a simple name";
    let message = "the path of the editor has characters that agents can't read";
    let path = path
        .to_str()
        .filter(|path| !path.contains(char::is_control));
    path.map(String::from).ok_or_else(|| failed(message, fix))
}

/// For a terminal of this system.
fn line_to_add(program: &str) -> String {
    let program = match cfg!(windows) {
        true => quote_for_windows(program),
        false => quote_for_unix(program),
    };
    format!("claude mcp add --scope user {NAME} -- {program} {AGENT}")
}

fn is_plain(text: &str, others: &str) -> bool {
    text.chars()
        .all(|c| c.is_ascii_alphanumeric() || others.contains(c))
}

fn quote_for_unix(text: &str) -> String {
    match is_plain(text, "/._-+") {
        true => text.into(),
        false => format!("'{}'", text.replace('\'', r"'\''")),
    }
}

/// Paths have no double quotes there.
fn quote_for_windows(text: &str) -> String {
    if is_plain(text, r"\:._-+") {
        text.into()
    } else if text.contains(['$', '`']) {
        // Only PowerShell gives these a meaning, and only it knows these quotes.
        format!("'{}'", text.replace('\'', "''"))
    } else {
        format!("\"{text}\"")
    }
}

fn failed(message: impl Into<String>, fix: impl Into<String>) -> Error {
    Error::Failed {
        message: message.into(),
        file: None,
        line: None,
        fix: Some(fix.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn paths_are_quoted_for_each_terminal() {
        for (path, unix) in [
            ("/opt/isotope-editor", "/opt/isotope-editor"),
            ("/my games/editor", "'/my games/editor'"),
            ("/it's/$HOME", r"'/it'\''s/$HOME'"),
        ] {
            assert_eq!(quote_for_unix(path), unix);
        }
        for (path, windows) in [
            (r"C:\Isotope\editor.exe", r"C:\Isotope\editor.exe"),
            (r"C:\it's here\a.exe", r#""C:\it's here\a.exe""#),
            (r"C:\it's $5\a.exe", r"'C:\it''s $5\a.exe'"),
        ] {
            assert_eq!(quote_for_windows(path), windows);
        }
    }

    #[test]
    fn only_entries_for_all_folders_count() {
        let said = |scope: &str, rest: &str| {
            Entry::read(&format!("isotope:\n  Scope: {scope} config\n  {rest}\n"))
        };
        let editor = |is_plain| Entry::Editor {
            program: "/a b/editor".into(),
            is_plain,
        };
        let command = "Command: /a b/editor\n  Args: --agent";
        assert_eq!(said("User", command), editor(true));
        let more = format!("{command}\n  Environment:\n    KEY=value");
        assert_eq!(said("User", &more), editor(false));
        assert_eq!(said("Local", command), Entry::None);
        assert_eq!(
            said("User", "Command: npx\n  Args: x --agent"),
            Entry::Other
        );
        assert_eq!(said("User", "Type: http\n  URL: http://a"), Entry::Other);
        assert_eq!(Entry::read(""), Entry::None);
    }

    #[test]
    fn programs_are_found_where_they_are() {
        let folder = Folder::new("setup-test").unwrap();
        let [first, second] = ["first", "second"].map(|name| folder.path().join(name));
        // A folder of that name is no program.
        fs::create_dir_all(first.join("claude.exe")).unwrap();
        fs::create_dir(&second).unwrap();
        let names = ["claude.exe", "claude.cmd"];
        let folders = [PathBuf::new(), first, second.clone()];
        assert_eq!(find_in(&folders, &names), None);
        fs::write(second.join("claude.cmd"), "").unwrap();
        assert_eq!(find_in(&folders, &names), Some(second.join("claude.cmd")));

        let editor = second.join("editor");
        let replaced = second.join("editor (deleted)");
        assert!(still_there(replaced.clone()).is_err());
        fs::write(&editor, "").unwrap();
        assert_eq!(still_there(replaced), Ok(editor.clone()));
        assert_eq!(still_there(editor.clone()), Ok(editor));
    }
}
