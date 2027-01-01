// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The command line of the Isotope Editor. `docs/commands.md` describes it.

use commands::Error;
use diagnostics::Diagnostics;
use isotope_editor::agents::setup::{self, Programs};
use isotope_editor::agents::{self, helper::Options};
use isotope_editor::command_line::{self, Answer, Asked};
use isotope_editor::crashes::CrashReports;
use isotope_editor::play_map::{join_play_map, play_map};
use isotope_editor::serve::{Session, serve};
use isotope_editor::terminal;
use isotope_editor::window::Editor;
use mcp::Server;
use platform_api::{Platform, WindowOptions};
use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

fn start_log() -> Result<Diagnostics, Error> {
    let config = diagnostics::Config {
        program: "isotope-editor",
        version: env!("CARGO_PKG_VERSION"),
        user_folder: project::user_folder(),
        console: "warn",
    };
    diagnostics::init(config).map_err(Error::failed)
}

fn answer(args: Vec<OsString>) -> Result<Answer, Error> {
    let args: Result<Vec<_>, _> = args.into_iter().map(OsString::into_string).collect();
    let args =
        args.map_err(|_| command_line::wrong("arguments", "UTF-8 text", "something else"))?;
    let mut registry = modules::assemble(isotope_editor::MODULES).map_err(Error::failed)?;
    let mut commands = isotope_editor::commands(&mut registry).map_err(Error::failed)?;
    let only_for_people = [
        play_map(),
        join_play_map(),
        setup::show_agent_setup(),
        setup::connect_claude_code(Programs::installed),
    ];
    for command in only_for_people {
        commands.register(command).map_err(Error::failed)?;
    }
    match command_line::parse(args, &commands, io::stdin())? {
        Asked::Help(text) => Ok(Answer::text(text)),
        Asked::Run(request) => {
            let diagnostics = start_log()?;
            if request.until_input_ends {
                command_line::end_with_input()?;
            }
            let mut context = isotope_editor::context(request.workspace.clone());
            context.insert(CrashReports::new(diagnostics.clone()));
            context.insert(diagnostics);
            Ok(command_line::run(&commands, &mut context, request))
        }
        Asked::Serve {
            project,
            workspace,
            json,
        } => {
            let diagnostics = start_log()?;
            let session = Session {
                project: project.clone(),
                workspace,
                assemble: || modules::assemble(isotope_editor::MODULES),
                window: None,
                crashes: Some(CrashReports::new(diagnostics)),
            };
            let invite = |server: &Server| {
                let invitation =
                    command_line::invitation(&project, &server.url(), server.secret(), json);
                let mut terminal = io::stdout();
                let written = terminal
                    .write_all(invitation.as_bytes())
                    .and_then(|()| terminal.flush());
                written.map_err(|error| Error::failed(format!("cannot show the secret: {error}")))
            };
            serve(session, invite, terminal::person(), || true)?;
            Ok(Answer::text(String::new()))
        }
        Asked::Agent => {
            let diagnostics = start_log()?;
            let no_folder = || Error::failed("the system does not say where your files belong");
            let options = Options {
                folder: agents::folder().ok_or_else(no_folder)?,
                started_in: std::env::current_dir().map_err(Error::failed)?,
                assemble: || modules::assemble(isotope_editor::MODULES),
                crashes: Some(CrashReports::new(diagnostics)),
            };
            let ended = agents::helper::run(options, io::stdin().lock(), io::stdout());
            // They would go on without their limits.
            outside_program::end_everything();
            ended?;
            Ok(Answer::text(String::new()))
        }
        Asked::Edit { project, workspace } => {
            let diagnostics = start_log()?;
            let platform: Box<dyn Platform> = registry.take().map_err(Error::failed)?;
            let mut editor = Editor::open(&mut registry, commands, project, workspace)?;
            editor.tell_about_crashes(CrashReports::new(diagnostics));
            if let Some(folder) = agents::folder() {
                editor.announce_in(folder);
            }
            let window = WindowOptions {
                title: "Isotope Editor".into(),
                width: 1280,
                height: 720,
                icon: None,
            };
            let result = platform.run(window, &mut editor);
            let logged = result.inspect_err(|error| tracing::error!(%error, "stopped"));
            logged.map_err(Error::failed)?;
            Ok(Answer::text(String::new()))
        }
    }
}

fn main() -> ExitCode {
    // This same program, started once more, reports crashes that it can't report itself.
    if let Some(code) = diagnostics::serve() {
        return code;
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let json = args.iter().any(|arg| arg == "--json");
    let answer = command_line::or_crashed(json, || {
        answer(args).unwrap_or_else(|error| Answer::error(&error, json))
    });
    let written = match answer.is_result {
        true => io::stdout().write_all(answer.text.as_bytes()),
        false => io::stderr().write_all(answer.text.as_bytes()),
    };
    match written {
        Ok(()) => answer.code.into(),
        Err(_) => ExitCode::FAILURE,
    }
}
