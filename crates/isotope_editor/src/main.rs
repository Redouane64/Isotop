// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The command line of the Isotope Editor. `docs/commands.md` describes it.

use commands::Error;
use isotope_editor::command_line::{self, Answer, Asked};
use mcp::Mcp;
use project::Workspace;
use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

fn start_log() -> Result<(), Error> {
    diagnostics::init(diagnostics::Config {
        program: "isotope-editor",
        version: env!("CARGO_PKG_VERSION"),
        directory: "logs".into(),
        console: "warn",
    })
    .map_err(|error| Error::failed(format!("cannot write a log to the folder logs: {error}")))?;
    Ok(())
}

fn answer(args: Vec<OsString>) -> Result<Answer, Error> {
    let args: Result<Vec<_>, _> = args.into_iter().map(OsString::into_string).collect();
    let args =
        args.map_err(|_| command_line::wrong("arguments", "UTF-8 text", "something else"))?;
    let mut registry = modules::assemble(isotope_editor::MODULES).map_err(Error::failed)?;
    let commands = isotope_editor::commands(&mut registry).map_err(Error::failed)?;
    let (project, workspace, json) = match command_line::parse(args, &commands, io::stdin())? {
        Asked::Help(text) => return Ok(Answer::text(text)),
        Asked::Run(request) => {
            start_log()?;
            let mut context = isotope_editor::context(request.workspace.clone());
            return Ok(command_line::run(&commands, &mut context, request));
        }
        Asked::Serve {
            project,
            workspace,
            json,
        } => (project, workspace, json),
    };
    start_log()?;
    let mut context = isotope_editor::context(workspace);
    context.get_mut::<Workspace>()?.limit_to(&project)?;
    let mcp: Mcp = registry.take().map_err(Error::failed)?;
    let server = mcp.start(command_line::instructions(&project));
    let server =
        server.map_err(|error| Error::failed(format!("cannot let agents connect: {error}")))?;
    // The secret goes to whoever started the program, and nowhere else.
    let text = command_line::invitation(&project, &server.url(), server.secret(), json);
    let mut stdout = io::stdout();
    let written = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush());
    written.map_err(|error| Error::failed(format!("cannot show the secret: {error}")))?;
    loop {
        server.answer_next(&commands, &mut context);
    }
}

fn main() -> ExitCode {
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
