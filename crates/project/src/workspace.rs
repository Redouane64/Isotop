// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;

use crate::commands::field;
use crate::values::NewFilePath;
use crate::{
    Error, FolderName, Problem, Project, ProjectSettings, SettingsFile, find_file, open, reason,
    resolve,
};

/// What commands work on. The program puts one in the `commands::Context`. It
/// only tells where something is that commands may reach, so that none can go
/// around the limits.
pub struct Workspace {
    pub(crate) folder: PathBuf,
    /// Set by [`limit_to`](Self::limit_to).
    project: Option<FolderName>,
    modules: Vec<&'static str>,
}

/// A file that a command made.
pub struct NewFile {
    /// Name of the command's input that holds `path`.
    pub input: String,
    /// Starts at the workspace. It can't lead out of it, or out of the only
    /// project that commands may reach.
    pub path: String,
    pub bytes: Vec<u8>,
}

impl Workspace {
    /// Commands reach the projects directly inside `folder`, and no others.
    /// `modules` are the names of those built into the program.
    pub fn new(folder: PathBuf, modules: Vec<&'static str>) -> Self {
        Self {
            folder,
            project: None,
            modules,
        }
    }

    /// From now on, commands reach only the project in this folder. It may have
    /// mistakes, so that commands can help to find them.
    pub fn limit_to(&mut self, folder: &str) -> Result<(), commands::Error> {
        let name: FolderName = field("folder", folder)?;
        let path = self.folder_of(&name)?;
        if !path.is_dir() {
            return Err(Error::new(&name, None, "is not a folder").into());
        }
        self.project = Some(name);
        Ok(())
    }

    /// The folders of all projects that commands may reach, also of those with
    /// mistakes.
    pub fn projects(&self) -> Result<Vec<String>, commands::Error> {
        let fail = |error| Error::new("the folder with the projects", None, reason(&error));
        let mut projects = Vec::new();
        for entry in fs::read_dir(&self.folder).map_err(fail)? {
            let name = entry.map_err(fail)?.file_name();
            let name = name.to_str().and_then(FolderName::new);
            if let Some(name) = name
                && let Ok(folder) = self.folder_of(&name)
                && folder.join(ProjectSettings::FILE).is_file()
            {
                projects.push(name.to_string());
            }
        }
        projects.sort();
        Ok(projects)
    }

    /// Where a project is or would be, if commands may reach it.
    pub(crate) fn folder_of(&self, name: &FolderName) -> Result<PathBuf, Error> {
        if let Some(project) = self.project.as_ref().filter(|project| *project != name) {
            return Err(outside(name, project));
        }
        let path = self.folder.join(&**name);
        match path.is_symlink() {
            true => Err(Error::new(name, None, "is a link")),
            false => Ok(path),
        }
    }

    /// Opens the project in the folder with this name. Errors name files from
    /// the workspace.
    pub fn open(&self, folder: &str) -> Result<Project, commands::Error> {
        Ok(self.open_place(folder)?.0)
    }

    /// Also returns where the project is, without links, so that other paths can be
    /// compared with it.
    pub fn open_place(&self, folder: &str) -> Result<(Project, PathBuf), commands::Error> {
        let name: FolderName = field("folder", folder)?;
        let path = self.folder_of(&name)?;
        let project = open(&path, &self.modules).map_err(|error| error.inside(&name))?;
        let place = path.canonicalize();
        let place = place.map_err(|error| Error::new(&name, None, reason(&error)))?;
        Ok((project, place))
    }

    /// Writes what a command made, all of it or nothing. Never changes a file
    /// that exists.
    pub fn write_new(&self, files: &[NewFile]) -> Result<(), commands::Error> {
        let mut made = Vec::new();
        for file in files {
            match self.write_one(file) {
                Ok(place) => made.push(place),
                Err(error) => {
                    for place in made {
                        let _ = fs::remove_file(place);
                    }
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    /// Where a command may make a file. Nothing is there yet.
    pub(crate) fn new_place(&self, input: &str, path: &str) -> Result<PathBuf, commands::Error> {
        let path: NewFilePath = field(input, path)?;
        let fail = |message: String| Error::new(&path, None, message);
        let (folder, inside) = self.split(&path)?;
        let (parent, name) = inside.rsplit_once('/').unwrap_or((".", inside));
        let parent = resolve(&folder, parent).map_err(|problem| match problem {
            Problem::Missing => fail("the folder to put it in does not exist".into()),
            Problem::Other(message) => fail(format!("its folder {message}")),
        })?;
        let place = parent.join(name);
        // Refuses links too, wherever they lead.
        match fs::symlink_metadata(&place) {
            Ok(_) => Err(exists(&path).into()),
            Err(_) => Ok(place),
        }
    }

    /// Where a file is that a command reads and that need not belong to a project.
    /// `input` is the name of the command's input that holds `path`.
    pub fn file_place(&self, input: &str, path: &str) -> Result<PathBuf, commands::Error> {
        let path: NewFilePath = field(input, path)?;
        let (folder, inside) = self.split(&path)?;
        let found = find_file(&folder, inside);
        Ok(found.map_err(|message| Error::new(&path, None, message))?)
    }

    /// The folder that a path may not lead out of, without links, and the rest of
    /// the path.
    fn split<'a>(&self, path: &'a str) -> Result<(PathBuf, &'a str), Error> {
        let (folder, inside) = match &self.project {
            None => (self.folder.clone(), path),
            Some(project) => match path.split_once('/') {
                Some((first, rest)) if first == &**project => (self.folder_of(project)?, rest),
                _ => return Err(outside(path, project)),
            },
        };
        let folder = folder.canonicalize();
        let folder = folder.map_err(|error| Error::new(path, None, reason(&error)))?;
        Ok((folder, inside))
    }

    /// Returns where the file is.
    fn write_one(&self, file: &NewFile) -> Result<PathBuf, commands::Error> {
        let NewFile { input, path, bytes } = file;
        let place = self.new_place(input, path)?;
        let fail = |message: String| Error::new(path, None, message);
        let mut file = File::create_new(&place).map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => exists(path),
            _ => fail(reason(&error)),
        })?;
        file.write_all(bytes).map_err(|error| {
            drop(file);
            let _ = fs::remove_file(&place);
            fail(format!("could not be written ({})", reason(&error)))
        })?;
        Ok(place)
    }
}

fn exists(file: &str) -> Error {
    Error::new(file, None, "already exists, and is left as it is")
        .with_fix("choose another name, or delete the file first")
}

fn outside(file: &str, project: &FolderName) -> Error {
    Error::new(file, None, "is outside the open project")
        .with_fix(format!("use a name inside {}", &**project))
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
