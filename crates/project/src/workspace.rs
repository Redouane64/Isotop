// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use assets::{EntryKind, Folder, Name, Source};
use cap_std::fs::{Dir, OpenOptions};

use crate::commands::field;
use crate::create::{FolderFile, write_folder};
use crate::files::Changed;
use crate::values::NewFilePath;
use crate::{
    Error, FindPackages, FindUses, FolderName, Project, ProjectSettings, SettingsFile, Uses,
    find_folder, in_file, open_files, packages, reason,
};

/// What commands work on. The program puts one in the `commands::Context`. It
/// only tells where something is that commands may reach, so that none can go
/// around the limits.
pub struct Workspace {
    pub(crate) folder: PathBuf,
    /// Set by [`limit_to`](Self::limit_to).
    project: Option<FolderName>,
    modules: Vec<&'static str>,
    pub(crate) find_uses: FindUses,
    find_packages: Box<FindPackages<'static>>,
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
            find_uses: |_, _| Ok(Uses::default()),
            find_packages: Box::new(packages::none),
        }
    }

    /// Where all the projects are.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// `check-project` then also checks the names that this finds, and reports its
    /// mistakes.
    pub fn with_find_uses(mut self, find_uses: FindUses) -> Self {
        self.find_uses = find_uses;
        self
    }

    /// Projects can then use packages.
    pub fn with_packages(mut self, find_packages: Box<FindPackages<'static>>) -> Self {
        self.find_packages = find_packages;
        self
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
        Ok(self.open_files(folder)?.0)
    }

    /// Also returns the files of the project.
    pub fn open_files(&self, folder: &str) -> Result<(Project, Folder), commands::Error> {
        let files = self.find_files(folder)?;
        let project = self.open_as(&files, None);
        Ok((project.map_err(|error| error.inside(folder))?, files))
    }

    pub(crate) fn open_as(
        &self,
        files: &Folder,
        changed: Option<Changed>,
    ) -> Result<Project, Error> {
        open_files(files, changed, &self.modules, &self.find_packages)
    }

    /// The same as [`find_files`](Self::find_files), but fails if it is no project.
    pub(crate) fn find_project(&self, folder: &str) -> Result<Folder, commands::Error> {
        let files = self.find_files(folder)?;
        let file = ProjectSettings::FILE;
        let found = files.find(file).map_err(|error| in_file(file, error));
        found.map_err(|error| error.inside(folder))?;
        Ok(files)
    }

    /// The folder of a project, which may not open.
    pub fn find_files(&self, folder: &str) -> Result<Folder, commands::Error> {
        let name: FolderName = field("folder", folder)?;
        self.files_at(&name, &self.folder_of(&name)?)
    }

    /// A project of the workspace to copy from, which can be another one than the only
    /// one that commands may reach. Nothing in it is ever changed.
    pub(crate) fn find_source(&self, name: &FolderName) -> Result<Folder, commands::Error> {
        let path = self.folder.join(&**name);
        if path.is_symlink() {
            return Err(Error::new(name, None, "is a link").into());
        }
        let files = self.files_at(name, &path)?;
        let file = ProjectSettings::FILE;
        let found = files.find(file).map_err(|error| in_file(file, error));
        found.map_err(|error| error.inside(name))?;
        Ok(files)
    }

    fn files_at(&self, name: &FolderName, path: &Path) -> Result<Folder, commands::Error> {
        let files = find_folder(path).map_err(|error| error.inside(name))?;
        // It could have become a link since the caller looked.
        if files.path().parent() != self.folder.canonicalize().ok().as_deref() {
            return Err(Error::new(name, None, "is a link").into());
        }
        Ok(files)
    }

    /// Writes what a command made, all of it or nothing. Never changes a file
    /// that exists.
    pub fn write_new(&self, files: &[NewFile]) -> Result<(), commands::Error> {
        let mut made = Vec::new();
        for file in files {
            match self.write_one(file) {
                Ok(place) => made.push(place),
                Err(error) => {
                    for (dir, place) in made {
                        let _ = dir.remove_file(place);
                    }
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    /// The same as [`write_new`](Self::write_new), but first makes the folders inside a
    /// project that are missing. Never makes a folder beside the projects. Removes the new
    /// folders again if a file can't be written.
    pub fn write_new_in_folders(&self, files: &[NewFile]) -> Result<(), commands::Error> {
        let mut made = Vec::new();
        let written = (files.iter())
            .try_for_each(|file| self.make_folders(file, &mut made))
            .and_then(|()| self.write_new(files));
        if written.is_err() {
            for (dir, folder) in made.into_iter().rev() {
                let _ = dir.remove_dir(folder);
            }
        }
        written
    }

    /// Adds the folders that it made to `made`, the outer ones first.
    fn make_folders(
        &self,
        file: &NewFile,
        made: &mut Vec<(Dir, PathBuf)>,
    ) -> Result<(), commands::Error> {
        let path: NewFilePath = field(&file.input, &file.path)?;
        let (folder, inside) = self.split(&path)?;
        let fail = |error: std::io::Error| Error::new(&path, None, reason(&error));
        let dir = folder.dir().map_err(fail)?;
        let Some((parent, _)) = inside.rsplit_once('/') else {
            return Ok(());
        };
        // Without a limit to one project, the first name is that of a project.
        let projects = usize::from(self.project.is_none());
        let mut place = PathBuf::new();
        for (i, name) in parent.split('/').enumerate() {
            place.push(name);
            if i < projects {
                continue;
            }
            match dir.create_dir(&place) {
                Ok(()) => made.push((dir.try_clone().map_err(fail)?, place.clone())),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                // `write_new` says what is wrong with a folder that can't be there.
                Err(_) => break,
            }
        }
        Ok(())
    }

    /// Fails if [`write_new_folder`](Self::write_new_folder) could not make this folder,
    /// before a command works for a long time.
    pub fn check_new_folder(&self, input: &str, path: &str) -> Result<(), commands::Error> {
        self.find_new(input, path)?;
        Ok(())
    }

    /// Makes a folder with files, all of it or nothing. `input` is the name of the
    /// command's input that holds `path`, which starts at the workspace.
    pub fn write_new_folder(
        &self,
        input: &str,
        path: &str,
        files: &[FolderFile],
    ) -> Result<(), commands::Error> {
        let (folder, place) = self.find_new(input, path)?;
        let dir = folder.dir();
        let dir = dir.map_err(|error| Error::new(path, None, reason(&error)))?;
        let written = write_folder(&dir, &place, &[], files);
        Ok(written.map_err(|(message, fix)| Error {
            fix: fix.map(String::from),
            ..Error::new(path, None, message)
        })?)
    }

    /// A place where nothing is yet, and the folder that it starts at.
    fn find_new(&self, input: &str, path: &str) -> Result<(Folder, PathBuf), commands::Error> {
        let path: NewFilePath = field(input, path)?;
        let (folder, inside) = self.split(&path)?;
        let place = new_place(&folder, &path, inside)?;
        Ok((folder, place))
    }

    /// The files directly in a folder that a command reads and that need not belong to
    /// a project, sorted by name. Fails if there are more than `max`.
    pub fn list_files(
        &self,
        input: &str,
        path: &str,
        max: usize,
    ) -> Result<Vec<String>, commands::Error> {
        let path: NewFilePath = field(input, path)?;
        let (folder, inside) = self.split(&path)?;
        let entries = Name::new(inside).and_then(|name| folder.list(&name, max));
        let entries = entries.map_err(|error| in_file(&path, error))?;
        let files = entries.into_iter().filter(|e| e.kind == EntryKind::File);
        let mut names: Vec<_> = files.map(|file| file.name).collect();
        names.sort();
        Ok(names)
    }

    /// The files with this ending beside the projects, sorted by name. None if commands
    /// may reach only one project.
    pub fn files_beside_projects(&self, ending: &str) -> Vec<String> {
        let entries = match self.project {
            None => fs::read_dir(&self.folder).ok(),
            Some(_) => None,
        };
        let entries = entries.into_iter().flatten().flatten();
        let files = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
        let names = files.filter_map(|file| file.file_name().into_string().ok());
        let mut names: Vec<_> = names.filter(|name| name.ends_with(ending)).collect();
        names.sort();
        names
    }

    /// Opens a file that a command reads and that need not belong to a project.
    /// `input` is the name of the command's input that holds `path`.
    pub fn open_file(&self, input: &str, path: &str) -> Result<File, commands::Error> {
        let path: NewFilePath = field(input, path)?;
        let (folder, inside) = self.split(&path)?;
        let file = folder
            .find(inside)
            .and_then(|place| folder.open_file(&place));
        Ok(file.map_err(|error| in_file(&path, error))?)
    }

    /// The folder that a path may not lead out of, and the rest of the path.
    fn split<'a>(&self, path: &'a str) -> Result<(Folder, &'a str), Error> {
        let (folder, inside) = match &self.project {
            None => (self.folder.clone(), path),
            Some(project) => match path.split_once('/') {
                Some((first, rest)) if first == &**project => (self.folder_of(project)?, rest),
                _ => return Err(outside(path, project)),
            },
        };
        let folder = Folder::open(&folder);
        let folder = folder.map_err(|error| Error::new(path, None, reason(&error)))?;
        Ok((folder, inside))
    }

    /// Returns where the file is, and the folder that this starts at.
    fn write_one(&self, file: &NewFile) -> Result<(Dir, PathBuf), commands::Error> {
        let NewFile { input, path, bytes } = file;
        let (folder, place) = self.find_new(input, path)?;
        let fail = |message: String| Error::new(path, None, message);
        let dir = folder.dir().map_err(|error| fail(reason(&error)))?;
        let mut options = OpenOptions::new();
        let options = options.write(true).create_new(true);
        let file = dir.open_with(&place, options);
        let mut file = file.map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => exists(path),
            _ => fail(reason(&error)),
        })?;
        file.write_all(bytes).map_err(|error| {
            drop(file);
            let _ = dir.remove_file(&place);
            fail(format!("could not be written ({})", reason(&error)))
        })?;
        Ok((dir, place))
    }
}

/// Where a command may make a file, from this folder. Nothing is there yet. `path`
/// is for errors.
pub(crate) fn new_place(folder: &Folder, path: &str, inside: &str) -> Result<PathBuf, Error> {
    let fail = |message: String| Error::new(path, None, message);
    let (parent, name) = inside.rsplit_once('/').unwrap_or((".", inside));
    let parent = folder.find(parent).map_err(|error| match error {
        assets::Error::Missing => fail("the folder to put it in does not exist".into()),
        error => fail(format!("its folder {error}")),
    })?;
    let place = parent.join(name);
    let dir = folder.dir().map_err(|error| fail(reason(&error)))?;
    // Refuses links too, wherever they lead.
    match dir.symlink_metadata(&place) {
        Ok(_) => Err(exists(path)),
        Err(_) => Ok(place),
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
