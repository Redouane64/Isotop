// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that give a map, a group or another text of a project a new name or a copy.

use crate::command_line::wrong;
use crate::files::{any_kind, check, mistakes, warnings};
use crate::names::{Word, find_uses, find_words};
use crate::references::{follow, name};
use commands::{Command, Context, Error};
use project::{
    FileKind, Project, ProjectSettings, SettingsFile, Step, Warning, Workspace, revision,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Places that a result lists.
const MAX_MENTIONS: usize = 100;

pub fn commands() -> [Command; 2] {
    [
        Command::changes_project(
            "rename-file",
            "Gives a map, a group or a file that list-files lists another name in the same \
             folder. isotope.toml and the menus then name the new one. Says where scripts, maps \
             and groups may still name the old one. Never replaces a file. Rename it back to \
             undo this.",
            rename_file,
        ),
        Command::changes_project(
            "copy-file",
            "Copies a map, a group or a file that list-files lists to a new file in the same \
             folder. Never replaces a file.",
            copy_file,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct FromTo {
    /// Name of the project's folder.
    folder: String,
    /// The file, such as maps/start.map, groups/table.group or menus/main.toml.
    file: String,
    /// The new file in the same folder, such as maps/cellar.map. There must be none yet.
    to: String,
}

#[derive(Serialize, JsonSchema)]
struct Copied {
    /// The new file.
    file: String,
    /// Names its version, for the next change.
    revision: String,
    /// What doesn't work with the new file, such as a script that defines the same as
    /// the old one. At most 20.
    warnings: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct Renamed {
    /// The new file.
    file: String,
    /// Names its version, for the next change.
    revision: String,
    /// Whether its earlier versions came along, so that they can still be undone. Not if
    /// there was once another file with the new name, whose versions are kept.
    keeps_history: bool,
    /// The files that now name the new one, with their new versions.
    changed: Vec<Followed>,
    /// Places that name the old file, or say the same word and mean something else. They
    /// were not changed. At most 100.
    mentions: Vec<Mention>,
    /// What worked until now. At most 20.
    warnings: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct Followed {
    /// The file.
    file: String,
    /// Names its version, for the next change.
    revision: String,
}

#[derive(Serialize, JsonSchema)]
struct Mention {
    /// The file.
    file: String,
    /// Its line, if it is known.
    line: Option<usize>,
}

fn failed(folder: &str, file: &str, message: String) -> Error {
    Error::Failed {
        message,
        file: Some(format!("{folder}/{file}")),
        line: None,
        fix: None,
    }
}

/// The kind of both files, and what the old one says.
fn read(workspace: &Workspace, input: &FromTo) -> Result<(FileKind, Vec<u8>), Error> {
    let FromTo { folder, file, to } = input;
    let kind = any_kind("file", file)?;
    any_kind("to", to)?;
    let in_folder = |file: &str| file.split_once('/').map(|(folder, _)| folder.to_string());
    let Some(inside) = in_folder(file) else {
        let message = "always has this name, because the game looks for it".into();
        return Err(failed(folder, file, message));
    };
    if in_folder(to).as_ref() != Some(&inside) {
        return Err(wrong(
            "to",
            &format!("a file in the folder {inside}"),
            &format!("{to:?}"),
        ));
    }
    let old = workspace.read(kind, folder, file)?;
    if kind == FileKind::File {
        let text = String::from_utf8_lossy(&old);
        // One that is broken already may still move.
        if let Err(error) = check(to, &text)?
            && check(file, &text)?.is_ok()
        {
            return Err(error.inside(folder).into());
        }
    }
    Ok((kind, old))
}

fn copy_file(context: &mut Context, input: FromTo) -> Result<Copied, Error> {
    let workspace = context.get::<Workspace>()?;
    let (kind, text) = read(workspace, &input)?;
    let FromTo { folder, to, .. } = &input;
    let before = mistakes(workspace, folder, workspace.open(folder))?;
    workspace.create(kind, folder, to, &text)?;
    let after = mistakes(workspace, folder, workspace.open(folder))?;
    Ok(Copied {
        file: format!("{folder}/{to}"),
        revision: revision(&text),
        warnings: warnings(folder, &[to], &before, after),
    })
}

fn rename_file(context: &mut Context, input: FromTo) -> Result<Renamed, Error> {
    let workspace = context.get::<Workspace>()?;
    let (kind, _) = read(workspace, &input)?;
    let FromTo { folder, file, to } = &input;
    // One that doesn't open can't say what names the file.
    let project = workspace.open(folder)?;
    let before = mistakes(workspace, folder, Ok(project.clone()))?;
    let mentions = mentions(&project, &input)?;
    let changes = changes(workspace, &project, &input)?;

    let mut done = Vec::new();
    let renamed = rename(workspace, kind, &input, &changes, &mut done);
    let (keeps_history, revision_now) = renamed.inspect_err(|_| {
        for undo in done.into_iter().rev() {
            // The first error is the one to report.
            let _ = match undo {
                Undo::Create(revision) => workspace.delete(kind, folder, to, &revision),
                Undo::Change(changed) => workspace
                    .step(FileKind::File, folder, changed, Step::Undo)
                    .map(drop),
            };
        }
    })?;
    let after = mistakes(workspace, folder, workspace.open(folder))?;
    let changed = changes.iter().map(|change| Followed {
        file: format!(
            "{folder}/{}",
            if change.file == *file {
                to
            } else {
                &change.file
            }
        ),
        revision: revision(change.new.as_bytes()),
    });
    Ok(Renamed {
        file: format!("{folder}/{to}"),
        revision: revision_now,
        keeps_history,
        changed: changed.collect(),
        mentions,
        warnings: warnings(folder, &[to], &before, after),
    })
}

struct Change {
    file: String,
    /// The version that it replaces.
    old: String,
    new: String,
}

enum Undo<'a> {
    /// With the revision of the new file.
    Create(String),
    Change(&'a str),
}

/// The new file is there before anything names it, and the old one until nothing does.
/// So the project opens at any moment. Returns whether the history came along, and the
/// revision of the new file.
fn rename<'a>(
    workspace: &Workspace,
    kind: FileKind,
    FromTo { folder, file, to }: &FromTo,
    changes: &'a [Change],
    done: &mut Vec<Undo<'a>>,
) -> Result<(bool, String), Error> {
    let change = |change: &'a Change, done: &mut Vec<Undo<'a>>| {
        let (name, new) = (&change.file, change.new.as_bytes());
        workspace.change(FileKind::File, folder, name, &change.old, new)?;
        done.push(Undo::Change(name));
        Ok::<_, Error>(())
    };
    // A menu can name itself.
    let (own, others): (Vec<_>, Vec<_>) = changes.iter().partition(|change| change.file == *file);
    for own in own {
        change(own, done)?;
    }
    let text = workspace.read(kind, folder, file)?;
    let revision = revision(&text);
    workspace.create(kind, folder, to, &text)?;
    done.push(Undo::Create(revision.clone()));
    for other in others {
        change(other, done)?;
    }
    let keeps_history = workspace.finish_renaming(kind, folder, file, to, &revision)?;
    Ok((keeps_history, revision))
}

/// What has to change in the project's own settings and menus.
fn changes(
    workspace: &Workspace,
    project: &Project,
    FromTo { folder, file, to }: &FromTo,
) -> Result<Vec<Change>, Error> {
    let files = project.text_files().map_err(|error| error.inside(folder))?;
    let mut changes = Vec::new();
    for (name, package) in files {
        let name: &str = &name;
        let can_name = name == ProjectSettings::FILE || name.starts_with("menus/");
        if !can_name || package.is_some() {
            continue;
        }
        let old = workspace.read(FileKind::File, folder, name)?;
        // A menu with a mistake already has a warning.
        let Ok(text) = std::str::from_utf8(&old) else {
            continue;
        };
        if check(name, text)?.is_err() {
            continue;
        }
        let fail = |message| failed(folder, name, message);
        let new = follow(name, text, file, to).map_err(fail)?;
        if new == text {
            continue;
        }
        if let Err(error) = check(name, &new)? {
            let message = format!(
                "nothing was changed, because it can't name {to}: {}",
                error.message
            );
            return Err(fail(message));
        }
        changes.push(Change {
            file: name.into(),
            old: revision(&old),
            new,
        });
    }
    Ok(changes)
}

/// Where maps, groups and scripts say the name.
fn mentions(
    project: &Project,
    FromTo { folder, file, to }: &FromTo,
) -> Result<Vec<Mention>, Error> {
    let mut found: Vec<(String, Option<usize>)> = Vec::new();
    let mut add = |place: &str, line| {
        let place = if place == file { to } else { place };
        let mention = (format!("{folder}/{place}"), line);
        if found.len() < MAX_MENTIONS && !found.contains(&mention) {
            found.push(mention);
        }
    };
    let name = name(file);
    if ["materials/", "surfaces/"]
        .iter()
        .any(|folder| file.starts_with(folder))
    {
        for used in find_uses(project.clone())?.uses {
            if used.name == *file {
                add(&used.file, used.line);
            }
        }
    }
    let is_path = name == file;
    find_words(project, &mut |place, line, word| {
        let Word::Any(word) = word else {
            return;
        };
        // Such as `open main`.
        let last = word.rsplit(' ').next();
        if word.contains(&**file) || (!is_path && last == Some(name)) {
            add(place, line);
        }
    })?;
    let mentions = found.into_iter();
    Ok(mentions
        .map(|(file, line)| Mention { file, line })
        .collect())
}
