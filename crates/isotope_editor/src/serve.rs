// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets coding agents work in a project.

use crate::command_line::{instructions, invitation};
use commands::{Commands, Context, Error};
use mcp::{Crashed, Mcp};
use modules::Registry;
use project::Workspace;
use std::io::{self, Write};
use std::path::PathBuf;

/// Shows on standard output how to connect, calls `on_start`, and then answers
/// agents for as long as `goes_on` returns true.
pub fn serve(
    project: &str,
    workspace: PathBuf,
    json: bool,
    on_start: impl FnOnce(),
    goes_on: impl Fn() -> bool,
) -> Result<(), Error> {
    let assemble = || -> Result<(Registry, Commands, Context), Error> {
        let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
        let commands = crate::commands(&mut registry).map_err(Error::failed)?;
        let mut context = crate::context(workspace.clone());
        context.get_mut::<Workspace>()?.limit_to(project)?;
        Ok((registry, commands, context))
    };
    let (mut registry, mut commands, mut context) = assemble()?;
    let mcp: Mcp = registry.take().map_err(Error::failed)?;
    let server = mcp.start(instructions(project));
    let server =
        server.map_err(|error| Error::failed(format!("cannot let agents connect: {error}")))?;
    // The secret goes to whoever started the program, and nowhere else.
    let text = invitation(project, &server.url(), server.secret(), json);
    let mut stdout = io::stdout();
    let written = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush());
    written.map_err(|error| Error::failed(format!("cannot show the secret: {error}")))?;
    on_start();
    while goes_on() {
        if let Err(Crashed) = server.answer_next(&commands, &mut context) {
            // Nothing that the crash left half done is used afterwards.
            (_, commands, context) = assemble()?;
        }
    }
    Ok(())
}
