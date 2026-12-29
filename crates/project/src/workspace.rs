// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;

use crate::commands::field;
use crate::values::NewFilePath;
use crate::{Error, FolderName, Problem, Project, open, reason, resolve};

/// What commands work on. The program puts one in the `commands::Context`.
pub struct Workspace {
    /// Commands reach the projects directly inside this folder, and no others.
    pub folder: PathBuf,
    /// Names of the modules built into the program.
    pub modules: Vec<&'static str>,
}

impl Workspace {
    /// Opens the project in the folder with this name. Errors name files from
    /// the workspace.
    pub fn open(&self, folder: &str) -> Result<Project, commands::Error> {
        let name: FolderName = field("folder", folder)?;
        let path = self.folder.join(&*name);
        if path.is_symlink() {
            return Err(Error::new(&name, None, "is a link").into());
        }
        Ok(open(&path, &self.modules).map_err(|error| error.inside(&name))?)
    }

    /// Writes what a command made. `path` starts at the workspace and can't lead
    /// out of it. `input` is the name of the command's input that holds it.
    /// Never changes a file that exists.
    pub fn write_new(&self, input: &str, path: &str, bytes: &[u8]) -> Result<(), commands::Error> {
        let path: NewFilePath = field(input, path)?;
        let fail = |message: String| Error::new(&path, None, message);
        let (parent, name) = path.rsplit_once('/').unwrap_or((".", &path));
        let folder = self
            .folder
            .canonicalize()
            .map_err(|error| fail(reason(&error)))?;
        let parent = resolve(&folder, parent).map_err(|problem| match problem {
            Problem::Missing => fail("the folder to put it in does not exist".into()),
            Problem::Other(message) => fail(format!("its folder {message}")),
        })?;
        let place = parent.join(name);
        // Refuses links too, wherever they lead.
        let mut file = File::create_new(&place).map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => fail("already exists, and is left as it is".into())
                .with_fix("choose another name, or delete the file first"),
            _ => fail(reason(&error)),
        })?;
        file.write_all(bytes).map_err(|error| {
            drop(file);
            let _ = fs::remove_file(&place);
            fail(format!("could not be written ({})", reason(&error)))
        })?;
        Ok(())
    }
}

impl Error {
    /// Names the file from the folder around the project, as commands do.
    pub fn inside(mut self, folder: &str) -> Self {
        self.file = format!("{folder}/{}", self.file);
        self
    }
}

impl From<Error> for commands::Error {
    fn from(error: Error) -> Self {
        Self::Failed {
            message: error.message,
            file: Some(error.file),
            line: error.line,
            fix: error.fix,
        }
    }
}
