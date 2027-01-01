// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows people and agents where the crash reports are.

use commands::{Command, Context, Error};
use diagnostics::Diagnostics;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

pub const SHOW: &str = "show-crash-reports";

/// Shows a folder to the person.
pub type OpenFolder = fn(&Path) -> io::Result<()>;

/// Where the crash reports of this program are. The command needs it in its context.
#[derive(Clone)]
pub struct CrashReports {
    pub diagnostics: Diagnostics,
    pub open_folder: OpenFolder,
}

impl CrashReports {
    pub fn new(diagnostics: Diagnostics) -> Self {
        Self {
            diagnostics,
            open_folder: diagnostics::open_folder,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct ShowCrashReports {
    /// Also opens the folder on the screen of the person.
    #[serde(default)]
    open: bool,
}

#[derive(Serialize, JsonSchema)]
struct Shown {
    /// Where the reports are, with the logs, and with the files of the game and the server.
    folder: String,
    /// The names of the files there that tell about crashes of the editor, or of a game that
    /// was tried out in it. The newest is first.
    reports: Vec<String>,
}

pub fn command() -> Command {
    Command::read_only(
        SHOW,
        "Says where the crash reports of the editor are, also of games that were tried out in \
         it. Nothing is sent to anyone.",
        show,
    )
}

fn show(context: &Context, input: ShowCrashReports) -> Result<Shown, Error> {
    let crashes = context.get::<CrashReports>()?;
    let folder = crashes.diagnostics.folder();
    let failed = |error| Error::failed(format!("cannot open {}: {error}", folder.display()));
    let reports = crashes.diagnostics.crash_reports().map_err(failed)?;
    if input.open {
        (crashes.open_folder)(folder).map_err(failed)?;
    }
    let names = reports.iter().filter_map(|report| report.file_name());
    Ok(Shown {
        folder: folder.display().to_string(),
        reports: names
            .map(|name| name.to_string_lossy().into_owned())
            .collect(),
    })
}
