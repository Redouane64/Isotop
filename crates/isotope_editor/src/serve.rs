// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets coding agents work in a project.

use crate::command_line::instructions;
use crate::crashes::CrashReports;
use crate::view::Eyes;
use commands::{Commands, Context, Error};
use mcp::{Crashed, Mcp, Question, Server};
use modules::{AssembleError, Registry};
use project::Workspace;
use std::path::PathBuf;

pub type Assemble = fn() -> Result<Registry, AssembleError>;

pub struct Session {
    pub project: String,
    pub workspace: PathBuf,
    /// Makes a registry with the commands for agents.
    pub assemble: Assemble,
    /// The window that agents may look at, if there is one.
    pub window: Option<Eyes>,
    /// What `show-crash-reports` shows, if this program has a log.
    pub crashes: Option<CrashReports>,
}

/// Calls `on_start` once agents can connect, and then answers them for as long as
/// `goes_on` returns true. The secret goes to `on_start` and nowhere else. `ask`
/// shows a question to the person without waiting, or drops it if there is nobody.
pub fn serve(
    session: Session,
    on_start: impl FnOnce(&Server) -> Result<(), Error>,
    mut ask: impl FnMut(Question),
    goes_on: impl Fn() -> bool,
) -> Result<(), Error> {
    let Session {
        project,
        workspace,
        assemble,
        window,
        crashes,
    } = session;
    let prepare = || -> Result<(Registry, Commands, Context), Error> {
        let mut registry = assemble().map_err(Error::failed)?;
        let commands = crate::commands(&mut registry).map_err(Error::failed)?;
        let mut context = crate::context(workspace.clone());
        context.get_mut::<Workspace>()?.limit_to(&project)?;
        if let Some(window) = &window {
            context.insert(window.clone());
        }
        if let Some(crashes) = &crashes {
            context.insert(crashes.clone());
        }
        Ok((registry, commands, context))
    };
    let (mut registry, mut commands, mut context) = prepare()?;
    let mcp: Mcp = registry.take().map_err(Error::failed)?;
    let server = mcp.start(instructions(&project));
    let mut server =
        server.map_err(|error| Error::failed(format!("cannot let agents connect: {error}")))?;
    on_start(&server)?;
    while goes_on() {
        if let Err(Crashed) = server.answer_next(&commands, &mut context, &mut ask) {
            // Nothing that the crash left half done is used afterwards.
            (_, commands, context) = prepare()?;
        }
    }
    Ok(())
}
