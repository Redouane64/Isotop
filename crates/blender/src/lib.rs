// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds the installed Blender, and lets it turn a .blend file into glTF Binary.
//! `docs/models.md` says what comes through.
//!
//! The file can come from a stranger, so nothing in it that is a script may run.

mod find;

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use assets::{Asset, Model};
use serde::Deserialize;

pub use find::{Version, find};
pub use outside_program::Problem;
use outside_program::{Ended, Folder, Input, Limits, Output};

/// What Blender runs. It writes the model and a [`Report`] into a folder.
const SCRIPT: &str = include_str!("convert.py");
const MAX_REPORT_BYTES: u64 = 1 << 20;

/// An installed Blender that is new enough.
#[derive(Clone, Debug)]
pub struct Blender {
    pub program: PathBuf,
    pub version: Version,
    /// A conversion that takes longer is ended.
    pub time_limit: Duration,
}

#[derive(Debug)]
pub struct Converted {
    pub glb: Vec<u8>,
    /// What is not in the model, or looks different, each with what to do about it.
    pub warnings: Vec<String>,
}

/// What the script says.
#[derive(Deserialize)]
struct Report {
    warnings: Vec<String>,
    problem: Option<Told>,
    /// For the log.
    details: Option<String>,
}

#[derive(Deserialize)]
struct Told {
    message: String,
    fix: String,
}

impl Blender {
    /// `file` is only read. Pictures and other files that it uses must be in the
    /// folder `project`. Setting `cancel` ends Blender soon after.
    pub fn convert(
        &self,
        file: &Path,
        project: &Path,
        cancel: &AtomicBool,
    ) -> Result<Converted, Problem> {
        if !file.is_file() {
            return Err(Problem::new(
                format!("there is no file {}", file.display()),
                "check its name",
            ));
        }
        let folder = Folder::new("blender").map_err(no_folder)?;
        let script = folder.path().join("convert.py");
        fs::write(&script, SCRIPT).map_err(no_folder)?;
        // Blender runs in another folder.
        let whole = |path: &Path| {
            std::path::absolute(path).map(without_prefix).map_err(|e| {
                Problem::new(
                    format!("{} can't be found: {e}", path.display()),
                    "check its name",
                )
            })
        };
        let (file, project) = (whole(file)?, whole(project)?);

        let mut command = Command::new(&self.program);
        command.args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "-noaudio",
        ]);
        if self.version >= Version(4, 2) {
            command.arg("--offline-mode");
        }
        command.args(["--python-exit-code", "1", "--python"]);
        command.arg(&script).arg("--");
        command.arg(&file).arg(&project).arg(folder.path());

        let ended = run(command, Input::Open, &folder, self.time_limit, cancel);
        let (ended, output) = ended.map_err(|e| {
            Problem::new(
                format!("Blender can't be started: {e}"),
                "check that Blender opens by itself, or install it again",
            )
        })?;
        match ended {
            Ended::Itself(_) | Ended::TooLarge => {}
            Ended::Cancelled => {
                return Err(Problem::new(
                    "the conversion was cancelled",
                    "start it again",
                ));
            }
            Ended::TimeUp => {
                return Err(Problem::new(
                    format!(
                        "Blender was not done after {} seconds",
                        self.time_limit.as_secs()
                    ),
                    "make the file simpler: fewer frames, points or simulations",
                ));
            }
        }
        // Nobody's folders belong in a log.
        let log = |text: &str| {
            let names = [(&project, "<project>"), (&folder.path().into(), "<folder>")];
            names.iter().fold(text.to_string(), |text, (path, name)| {
                text.replace(&*path.to_string_lossy(), name)
            })
        };
        let report = read_report(&folder.path().join("report.json"));
        let Some(report) = report else {
            tracing::debug!(output = log(&output), "Blender crashed");
            return Err(Problem::new(
                format!("Blender {} crashed on the file", self.version),
                "open the file in Blender and save it again. If that fails, it is damaged",
            ));
        };
        if let Some(problem) = report.problem {
            let details = log(&report.details.unwrap_or_default());
            tracing::debug!(details, output = log(&output), "Blender did not convert");
            return Err(Problem::new(problem.message, problem.fix));
        }
        Ok(Converted {
            glb: read_model(&folder.path().join("model.glb"))?,
            warnings: report.warnings,
        })
    }
}

fn run(
    mut command: Command,
    input: Input,
    folder: &Folder,
    time: Duration,
    cancel: &AtomicBool,
) -> io::Result<(Ended, String)> {
    // Otherwise, Blender runs the scripts that a person installed.
    for name in ["RESOURCES", "CONFIG", "SCRIPTS", "EXTENSIONS", "DATAFILES"] {
        command.env(format!("BLENDER_USER_{name}"), folder.path());
    }
    let limits = Limits {
        time,
        folder_bytes: None,
        memory_bytes: None,
    };
    outside_program::run(command, input, Output::WithErrors, folder, limits, cancel)
}

/// `\\?\C:\game` as `C:\game`. Rust writes full paths of Windows in the first way, and
/// Blender takes two slashes at the start for the folder of the file.
fn without_prefix(path: PathBuf) -> PathBuf {
    let short = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"));
    match short {
        Some(short) if short.get(1..2) == Some(":") => short.into(),
        _ => path,
    }
}

fn no_folder(error: io::Error) -> Problem {
    Problem::new(
        format!("a temporary folder can't be made: {error}"),
        "make room on the disk",
    )
}

fn read_report(path: &Path) -> Option<Report> {
    let mut text = Vec::new();
    let file = File::open(path).ok()?;
    file.take(MAX_REPORT_BYTES).read_to_end(&mut text).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Whoever uses the model checks the rest.
fn read_model(path: &Path) -> Result<Vec<u8>, Problem> {
    let max = Model::MAX_FILE_BYTES;
    let mut glb = Vec::new();
    let read = File::open(path).and_then(|file| file.take(max as u64 + 1).read_to_end(&mut glb));
    if let Err(error) = read {
        return Err(Problem::new(
            format!("the model that Blender made can't be read: {error}"),
            "try again",
        ));
    }
    if glb.len() > max {
        return Err(Problem::new(
            format!("the model is larger than {} MiB", max >> 20),
            "use fewer points and smaller pictures, and record fewer frames of simulations",
        ));
    }
    Ok(glb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_gets_the_usual_paths_of_windows() {
        for (path, expected) in [
            (r"\\?\C:\game\a.blend", r"C:\game\a.blend"),
            (r"\\?\UNC\server\game", r"\\?\UNC\server\game"),
            (r"C:\game", r"C:\game"),
            ("/home/ada/game", "/home/ada/game"),
        ] {
            assert_eq!(without_prefix(path.into()), Path::new(expected));
        }
    }
}
