// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns arguments into a call of a command, and its result into text or JSON.

use commands::{Call, CommandInfo, Commands, Context, Error, MAX_BYTES, Problem};
use serde_json::{Map, Value, json};
use std::fmt::Write;
use std::io::Read;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;

const HELP: &str = "\
isotope-editor [options] COMMAND [--INPUT VALUE]...
isotope-editor [options] --edit [PROJECT]
isotope-editor [options] --mcp PROJECT
isotope-editor --agent

  --workspace FOLDER  the folder that holds your projects (default: this one)
  --input JSON        all of the command's input as one JSON object, or - to
                      read that from standard input
  --json              print the result, or the error, as one line of JSON
  --confirm           the user agreed to this very call
  --until-input-ends  end as soon as standard input does, and so together with
                      the program that started this one
  --edit PROJECT      open a window that shows the maps of the project in this
                      folder, and every change to them. Without a project, the
                      window lists them all and makes new ones
  --mcp PROJECT       let coding agents on this computer work in the project in
                      this folder, until you stop the program
  --agent             for the settings of a coding agent, which starts this
                      itself: finds the window of the editor, or works without
                      one, and follows the project that is open
  --help              explain the command, or list them all

Exit codes: 0 done, 1 the command failed, 2 the command or its input is wrong,
3 the user must confirm first, 101 the program crashed.
";

const FAILED: u8 = 1;
const WRONG_USE: u8 = 2;
const NOT_CONFIRMED: u8 = 3;
/// What Rust programs return after a panic.
const CRASHED: u8 = 101;

pub enum Asked {
    Help(String),
    Run(Request),
    /// To let agents work in a project.
    Serve {
        project: String,
        workspace: PathBuf,
        json: bool,
    },
    /// To connect the agent that started this program to what is open.
    Agent,
    /// To open the window, with a project if there is one.
    Edit {
        project: Option<String>,
        workspace: PathBuf,
    },
}

#[derive(Debug)]
pub struct Request {
    pub command: String,
    pub input: Value,
    pub workspace: PathBuf,
    pub json: bool,
    pub confirmed: bool,
    /// Whether to call `end_with_input` first.
    pub until_input_ends: bool,
}

/// What the program prints before it ends.
pub struct Answer {
    pub text: String,
    /// It belongs on standard output. Otherwise it is an error for people.
    pub is_result: bool,
    pub code: u8,
}

pub fn parse(args: Vec<String>, commands: &Commands, stdin: impl Read) -> Result<Asked, Error> {
    if args.iter().map(String::len).sum::<usize>() > MAX_BYTES {
        let expected = format!("at most {MAX_BYTES} bytes");
        return Err(wrong("input", &expected, "more"));
    }
    let mut command: Option<&CommandInfo> = None;
    let mut workspace = None;
    let mut whole_input = None;
    let mut project = None;
    let mut edited = None;
    let mut fields = Map::new();
    let (mut json, mut confirmed, mut help, mut agent) = (false, false, false, false);
    let mut until_input_ends = false;
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        let Some(option) = arg.strip_prefix("--") else {
            if command.is_some() {
                return Err(wrong(&arg, "an input such as --folder my-game", "no name"));
            }
            let known = commands.list().find(|info| info.name == arg);
            // Only to get the error that every caller gets.
            command = Some(known.ok_or(Error::UnknownCommand { command: arg })?);
            continue;
        };
        let (name, mut value) = match option.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (option, None),
        };
        let flag = match name {
            "json" => Some(&mut json),
            "confirm" => Some(&mut confirmed),
            "help" => Some(&mut help),
            "agent" if command.is_none() => Some(&mut agent),
            "until-input-ends" => Some(&mut until_input_ends),
            _ => None,
        };
        if let Some(flag) = flag {
            if value.is_some() {
                return Err(wrong(&format!("--{name}"), "no value", "one"));
            }
            *flag = true;
            continue;
        }
        let field = name.replace('-', "_");
        let schema = command.map(|info| &info.input_schema["properties"][&field]);
        if value.is_none() && schema.is_some_and(|schema| commands::takes(schema, "boolean")) {
            value = Some("true".into());
        }
        let is_last = args.peek().is_none_or(|next| next.starts_with("--"));
        if name == "edit" && schema.is_none() && value.is_none() && is_last {
            if edited.replace(None).is_some() {
                return Err(wrong("--edit", "one of it", "two"));
            }
            continue;
        }
        let value = value
            .or_else(|| args.next())
            .ok_or_else(|| wrong(&format!("--{name}"), "a value", "nothing"))?;
        let repeated = match (name, schema) {
            ("workspace", _) => workspace.replace(PathBuf::from(value)).is_some(),
            ("mcp", None) => project.replace(value).is_some(),
            ("edit", None) => edited.replace(Some(value)).is_some(),
            ("input", _) => whole_input.replace(value).is_some(),
            (_, Some(schema)) => fields
                .insert(field, commands::read_value(schema, value))
                .is_some(),
            (_, None) => {
                let expected = "--workspace, --input, --edit, --mcp, --agent, --json, --confirm, \
                    --until-input-ends or --help before the name of the command, and its input \
                    after that";
                return Err(wrong(&format!("--{name}"), expected, "another option"));
            }
        };
        if repeated {
            return Err(wrong(&format!("--{name}"), "one value", "two"));
        }
    }
    if help {
        return Ok(Asked::Help(match command {
            Some(info) => info.to_markdown(),
            None => overview(commands),
        }));
    }
    if agent {
        let is_alone = command.is_none() && workspace.is_none() && whole_input.is_none();
        if !is_alone
            || json
            || confirmed
            || until_input_ends
            || edited.is_some()
            || project.is_some()
        {
            return Err(wrong("--agent", "nothing else beside it", "something"));
        }
        return Ok(Asked::Agent);
    }
    let workspace = workspace.unwrap_or_else(|| ".".into());
    if until_input_ends && (command.is_none() || whole_input.as_deref() == Some("-")) {
        let expected = "a command, and its input not from standard input";
        return Err(wrong("--until-input-ends", expected, "something else"));
    }
    if let Some(edited) = edited {
        if command.is_some() || whole_input.is_some() || confirmed || project.is_some() {
            let expected = "no command, --input, --confirm or --mcp";
            return Err(wrong("--edit", expected, "one"));
        }
        return Ok(Asked::Edit {
            project: edited,
            workspace,
        });
    }
    if let Some(project) = project {
        // Nobody can agree beforehand to calls that an agent has yet to make.
        if command.is_some() || whole_input.is_some() || confirmed {
            return Err(wrong("--mcp", "no command, --input or --confirm", "one"));
        }
        return Ok(Asked::Serve {
            project,
            workspace,
            json,
        });
    }
    let command = command.ok_or_else(|| wrong("COMMAND", "a command; see --help", "nothing"))?;
    let input = match whole_input {
        Some(_) if !fields.is_empty() => {
            return Err(wrong("--input", "no other input beside it", "some"));
        }
        Some(text) if text == "-" => read_input(stdin)?,
        Some(text) => commands::parse(text.as_bytes())?,
        None => Value::Object(fields),
    };
    Ok(Asked::Run(Request {
        command: command.name.clone(),
        input,
        workspace,
        json,
        confirmed,
        until_input_ends,
    }))
}

/// Ends the program together with the one that started it, even if that one crashes, because
/// the system then closes the input. Every command can stop at any moment: what it writes is
/// as safe as in a crash.
pub fn end_with_input() -> Result<(), Error> {
    let wait = || {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        // They would go on without their limits.
        outside_program::end_everything();
        // Nothing was done to the end, and nobody is left to read why.
        std::process::exit(FAILED.into());
    };
    let thread = std::thread::Builder::new().name("input".into());
    thread.spawn(wait).map_err(Error::failed)?;
    Ok(())
}

/// Stops soon after the largest input there may be.
fn read_input(stdin: impl Read) -> Result<Value, Error> {
    let mut text = Vec::new();
    stdin
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut text)
        .map_err(|error| Error::failed(format!("cannot read standard input: {error}")))?;
    commands::parse(&text)
}

fn overview(commands: &Commands) -> String {
    let mut text = format!("{HELP}\nCommands:\n");
    for info in commands.list() {
        let _ = write!(text, "\n  {}\n      {}\n", info.name, info.description);
    }
    text
}

pub fn wrong(field: &str, expected: &str, found: &str) -> Error {
    Error::InvalidInput {
        problems: vec![Problem {
            field: field.chars().take(60).collect(),
            expected: expected.into(),
            found: found.into(),
        }],
    }
}

/// Whoever reads the JSON gets an answer even if the program crashes on the way.
pub fn or_crashed(json: bool, answer: impl FnOnce() -> Answer) -> Answer {
    // Nothing that the crash left half done is used afterwards.
    std::panic::catch_unwind(AssertUnwindSafe(answer)).unwrap_or_else(|_| {
        let fix = match diagnostics::crash_report() {
            Some(path) => format!("read the crash report {}", path.display()),
            None => "read standard error, which says what happened".into(),
        };
        let error = json!({
            "error": "crashed",
            "message": "the program crashed, which is a mistake in Isotope",
            "fix": fix,
        });
        Answer {
            // The crash report has already told people.
            text: if json {
                format!("{error}\n")
            } else {
                String::new()
            },
            is_result: json,
            code: CRASHED,
        }
    })
}

pub fn run(commands: &Commands, context: &mut Context, request: Request) -> Answer {
    let call = Call {
        command: &request.command,
        input: request.input,
        confirmed: request.confirmed,
    };
    match commands.run(context, call) {
        Err(error) => Answer::error(&error, request.json),
        Ok(result) if request.json => Answer::text(format!("{result}\n")),
        // Schemas are JSON, so people get the same facts as tables.
        Ok(_) if request.command == "list-commands" => Answer::text(commands.to_markdown()),
        // Its lines matter, and it comes from the program itself.
        Ok(result) if request.command == "show-licenses" => {
            Answer::text(result["text"].as_str().unwrap_or_default().into())
        }
        Ok(result) => Answer::text(for_terminal(&commands::to_text(&result))),
    }
}

/// Tells the model of an agent what it can't see in the commands themselves.
pub fn instructions(project: &str) -> String {
    format!(
        "These are the commands of the Isotope Editor, for the open project. They reach only its \
         folder, {project}: always give {project} as `folder`, because maps of the engine \
         itself are used without it, and start `output` with {project}/. Errors \
         name the file and line, and how to fix it. Never calculate places from the lines \
         yourself: list-things says what is in a map, with sizes and links, and find-in-map \
         what is at a point, along a line or in a box, and whether a player fits there. To \
         change things of a map by name, such as to resize, paint, move or link a door, or to \
         add some, use change-things. To write its lines yourself, use read-map, then edit-map \
         with the revision. only_try of both changes nothing and says what would happen. Then \
         use compile-map and screenshot, and run-game to see what happens. undo-map takes \
         changes back. create-map makes a map. show-guide, list-entity-types and list-materials \
         say what a map can have. Menus, controls, settings, translations, scripts, \
         materials and isotope.toml are texts too: use list-files, read-file, then write-file or \
         edit-file with the revision, and undo-file. rename-file and copy-file take these, maps \
         and groups, and never replace a file. delete-file needs the user's permission. \
         list-scripts says which scripts a map uses. screenshot-menu shows a menu, and \
         try-menu presses its buttons. When the \
         person says here, this, that wall or what I'm looking at, call show-view first: it \
         shows what they see in the window of the editor, with the lines of the map there. To \
         show the person a place, use show-in-view: it selects things there and moves the view \
         to them."
    )
}

/// Tells people how to connect an agent, or as JSON, a program.
pub fn invitation(project: &str, url: &str, secret: &str, json: bool) -> String {
    if json {
        return format!("{}\n", json!({ "url": url, "secret": secret }));
    }
    format!(
        "Coding agents on this computer can now work in the project {project}.\n\n\
         \x20 address  {url}\n\
         \x20 header   Authorization: Bearer {secret}\n\n\
         Claude Code needs neither: run isotope-editor connect-claude-code once instead, and it \
         finds every project by itself.\n\n\
         Give the secret only to agents you trust. It works until you stop this program with \
         Ctrl+C.\n"
    )
}

impl Answer {
    pub fn text(text: String) -> Self {
        Self {
            text,
            is_result: true,
            code: 0,
        }
    }

    pub fn error(error: &Error, json: bool) -> Self {
        let code = match error {
            Error::Failed { .. } => FAILED,
            Error::UnknownCommand { .. } | Error::InvalidInput { .. } => WRONG_USE,
            Error::NeedsConfirmation { .. } => NOT_CONFIRMED,
        };
        let folder_fix = match error {
            Error::InvalidInput { problems } => problems.iter().find_map(path_as_folder),
            _ => None,
        };
        let fix = match error {
            Error::Failed { fix, .. } => fix.as_deref(),
            Error::UnknownCommand { .. } => Some("use a command from list-commands"),
            // Every other problem says what is expected.
            Error::InvalidInput { .. } => folder_fix.as_deref(),
            Error::NeedsConfirmation { .. } => {
                Some("ask the user, and add --confirm only if they agree")
            }
        };
        let text = if json {
            let mut value = error.to_json();
            if let Some(fix) = fix {
                value["fix"] = fix.into();
            }
            format!("{value}\n")
        } else {
            let fix = fix.map_or_else(String::new, |fix| format!("fix: {fix}\n"));
            for_terminal(&format!("error: {error}\n{fix}"))
        };
        Self {
            text,
            is_result: json,
            code,
        }
    }
}

/// What to write instead of a path after `--folder`, which takes only the name of a
/// project's folder. `None` for any other problem.
fn path_as_folder(problem: &Problem) -> Option<String> {
    let is_separator = |c: char| c == '/' || c == '\\';
    if problem.field != "folder" || !problem.found.contains(is_separator) {
        return None;
    }
    let general = "--folder takes only the name of a project's folder; give the folder that \
        holds it with --workspace";
    // `found` is the text as Rust shows it, cut after 60 characters. Only a whole and
    // plain one tells what both options should be.
    let plain = |c: char| c.is_alphanumeric() || is_separator(c) || "-_.:".contains(c);
    let found = problem.found.replace("\\\\", "\\");
    let path = found
        .strip_prefix('"')
        .and_then(|path| path.strip_suffix('"'));
    let parts = path
        .filter(|path| path.chars().count() < 60 && path.chars().all(plain))
        .map(|path| path.trim_end_matches(is_separator))
        .and_then(|path| Some((path, path.rfind(is_separator)?)))
        .map(|(path, at)| (&path[..at], &path[at..=at], &path[at + 1..]))
        .filter(|(_, _, name)| project::FolderName::new(name).is_some());
    Some(match parts {
        // The project is in the root.
        Some(("", root, name)) => format!("{general} {root}, and --folder {name}"),
        Some((holder, _, name)) => format!("{general} {holder}, and --folder {name}"),
        None => general.into(),
    })
}

/// Names and messages can come from a stranger's project, and control codes in
/// them could change what the terminal shows.
pub fn for_terminal(text: &str) -> String {
    let shown = |c: char| match c.is_control() && c != '\n' {
        true => char::REPLACEMENT_CHARACTER,
        false => c,
    };
    text.chars().map(shown).collect()
}
