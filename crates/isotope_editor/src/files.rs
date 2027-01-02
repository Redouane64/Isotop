// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that read and change the texts of a project besides its maps: menus,
//! controls, settings, translations, scripts and materials.

use assets::{Asset, Importers, Material, Name, Surface};
use commands::{Command, Context, Error};
use content::{Maps, left_out_scripts};
use controls::Controls;
use item_scripts::ItemScripts;
use menus::Menu;
use modules::Registry;
use project::{
    FileKind, FilePath, GroupPath, MapPath, NewText, Project, ProjectSettings, SettingsFile,
    ShortName, Step, Warning, Workspace,
};
use schemars::JsonSchema;
use script_api::Languages;
use serde::{Deserialize, Serialize};
use settings::GameSettings;
use view_scripts::ViewScripts;
use world::EntityTypes;

use crate::command_line::wrong;
use crate::edit::{
    Edit, Lines, Version, WhichLines, apply, few_enough, line_end, lines, read_version, refused,
    single_lines,
};
use crate::packs::mistake_in;
use crate::used_files::find_used_files;

/// Warnings after one change.
pub const MAX_WARNINGS: usize = 20;
/// Files that write-files takes at once.
const MAX_WRITTEN: usize = 50;

pub fn commands() -> [Command; 8] {
    [
        Command::read_only(
            "list-files",
            "Lists the texts of a project besides its maps and groups: isotope.toml, \
             settings.toml, and the menus, controls, texts, scripts, item scripts, view \
             scripts, materials and surfaces. With a map, only those that it uses: the scripts of its \
             entities and what they name, its view scripts, menus, controls and materials, \
             and what every map needs.",
            list_files,
        ),
        Command::read_only(
            "read-file",
            "Shows the lines of one of the files that list-files or list-groups lists, with their \
             numbers: all, a range, or only those that contain a text. Also shows files of \
             packages, which can't be changed. show-guide explains what they mean.",
            read_file,
        ),
        Command::changes_project(
            "write-file",
            "Adds one of the files that list-files can list, or replaces all lines of one. \
             Refuses what the game could not read, and says why. A name of something that the \
             project doesn't have yet is only a warning, so files can be made in any order. \
             undo-file takes a replacement back.",
            write_file,
        ),
        Command::changes_project(
            "write-files",
            "Does what write-file does for several files at once: adds new ones and replaces \
             all lines of others. Checks all of them first, and writes either all or none. \
             undo-file takes each replacement back.",
            write_files,
        ),
        Command::changes_project(
            "edit-file",
            "Changes lines of a file that list-files lists: adds, replaces or removes them. \
             Makes all the edits or, if the game could not read the file then, none. undo-file \
             takes them back.",
            edit_file,
        ),
        Command::needs_confirmation(
            "delete-file",
            "Deletes a map, a group or a file that list-files lists, but not the map that opens \
             first. What still names it stops working. undo-file, or undo-map for a map, \
             brings it back as long as the folder .isotope of the project is kept. Also \
             deletes a PNG file of the project, such as a picture that screenshot made, and \
             a model that import-models made. Nothing brings these back.",
            delete_file,
        ),
        Command::changes_project(
            "undo-file",
            "Takes back the last change that write-file, edit-file or delete-file made to a \
             file, also one from before the program was started. Can be repeated.",
            |context, input| step(context, input, Step::Undo),
        ),
        Command::changes_project(
            "redo-file",
            "Makes the last change again that undo-file took back.",
            |context, input| step(context, input, Step::Redo),
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct ListFiles {
    /// Name of the project's folder.
    folder: String,
    /// Lists only the files that this map uses, such as maps/start.map. Scripts can put
    /// names together, so what only those name can be missing.
    #[serde(default)]
    map: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct FileList {
    /// Sorted by name.
    files: Vec<Listed>,
}

#[derive(Serialize, JsonSchema)]
struct Listed {
    /// The file, as the other commands take it.
    file: String,
    /// The package that it comes from, if it is not the project's own. Such a file can't
    /// be changed, but one of the project with the same name takes its place.
    package: Option<String>,
}

fn list_files(context: &Context, input: ListFiles) -> Result<FileList, Error> {
    let project = context.get::<Workspace>()?.open(&input.folder)?;
    let files = project.text_files();
    let files = files.map_err(|error| error.inside(&input.folder))?;
    let used = input.map.as_deref();
    let used = used.map(|map| find_used_files(context, &input.folder, map));
    let used = used.transpose()?;
    let is_wanted = |file: &str| {
        let has = |used: &Vec<String>| used.iter().any(|used| used == file);
        used.as_ref().is_none_or(has)
    };
    let files = files.into_iter().filter(|(file, _)| is_wanted(file));
    let files = files.map(|(file, package)| Listed {
        file: file.to_string(),
        package: package.map(|package| package.to_string()),
    });
    Ok(FileList {
        files: files.collect(),
    })
}

#[derive(Deserialize, JsonSchema)]
struct ReadFile {
    /// Name of the project's folder.
    folder: String,
    /// The file, such as menus/main.toml, groups/table.group or isotope.toml.
    file: String,
    #[serde(flatten)]
    which: WhichLines,
}

#[derive(Serialize, JsonSchema)]
struct FileLines {
    /// The file.
    file: String,
    /// The package that it comes from. Then it can't be changed, but one of the project
    /// with the same name takes its place, or a script with the same type.
    #[serde(skip_serializing_if = "Option::is_none")]
    package: Option<String>,
    #[serde(flatten)]
    lines: Lines,
}

fn read_file(context: &Context, input: ReadFile) -> Result<FileLines, Error> {
    let ReadFile {
        folder,
        file,
        which,
    } = input;
    let workspace = context.get::<Workspace>()?;
    let (bytes, package) = match kind_of(&file) {
        FileKind::File => workspace.read_file(&folder, &file)?,
        kind => (workspace.read(kind, &folder, &file)?, None),
    };
    let file = format!("{folder}/{file}");
    let lines = lines(&file, &bytes, &which)?;
    Ok(FileLines {
        file,
        package: package.map(|package| package.to_string()),
        lines,
    })
}

#[derive(Deserialize, JsonSchema)]
struct WriteFile {
    /// Name of the project's folder.
    folder: String,
    /// The file, such as menus/main.toml, controls/usual.toml, texts/german.toml,
    /// settings.toml or isotope.toml, or one in scripts, item-scripts or view-scripts.
    file: String,
    /// All its lines.
    lines: Vec<String>,
    /// The version to replace, as read-file or the last change gave it. Refused if the
    /// file has changed since. Leave it out for a new file.
    #[serde(default)]
    revision: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Changed {
    /// The file.
    file: String,
    #[serde(flatten)]
    version: Version,
    /// Parts that don't work yet, such as names of files that are still missing: all in
    /// this file, and what the change broke in others. At most 20.
    warnings: Vec<Warning>,
}

fn write_file(context: &mut Context, input: WriteFile) -> Result<Changed, Error> {
    let WriteFile {
        folder,
        file,
        lines,
        revision,
    } = input;
    single_lines("lines", &lines)?;
    let workspace = context.get::<Workspace>()?;
    let Some(revision) = revision else {
        refuse_present(workspace, &folder, &file)?;
        let text = joined(&lines, "\n");
        return change(workspace, &folder, &file, &text, || {
            workspace.create(FileKind::File, &folder, &file, text.as_bytes())
        });
    };
    let old = read_version(context, FileKind::File, &folder, &file, &revision)?;
    let text = joined(&lines, line_end(&old));
    change(workspace, &folder, &file, &text, || {
        workspace.change(FileKind::File, &folder, &file, &revision, text.as_bytes())
    })
}

/// Fails if the project has this file, which a call without a revision would make.
fn refuse_present(workspace: &Workspace, folder: &str, file: &str) -> Result<(), Error> {
    match workspace.read(FileKind::File, folder, file) {
        Ok(_) => {
            let fix = "read it with read-file, and give its revision to replace it";
            Err(Error::Failed {
                message: "already exists".into(),
                file: Some(format!("{folder}/{file}")),
                line: None,
                fix: Some(fix.into()),
            })
        }
        Err(error @ Error::InvalidInput { .. }) => Err(error),
        Err(_) => Ok(()),
    }
}

#[derive(Deserialize, JsonSchema)]
struct WriteFiles {
    /// Name of the project's folder.
    folder: String,
    /// The files, each of them once.
    #[schemars(length(min = 1, max = 50))]
    files: Vec<NewFile>,
}

#[derive(Deserialize, JsonSchema)]
struct NewFile {
    /// The file, as write-file takes it, such as menus/main.toml.
    file: String,
    /// All its lines.
    lines: Vec<String>,
    /// The version to replace, as read-file or the last change gave it. Refused if the
    /// file has changed since. Leave it out for a new file.
    #[serde(default)]
    revision: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct ChangedFiles {
    /// The files, in the order of the input.
    files: Vec<Written>,
    /// Parts that don't work yet, such as names of files that are still missing: all in
    /// these files, and what the change broke in others. At most 20.
    warnings: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct Written {
    /// The file.
    file: String,
    #[serde(flatten)]
    version: Version,
}

fn write_files(context: &mut Context, input: WriteFiles) -> Result<ChangedFiles, Error> {
    let WriteFiles { folder, files } = input;
    if !(1..=MAX_WRITTEN).contains(&files.len()) {
        let expected = format!("1 to {MAX_WRITTEN} files");
        return Err(wrong("files", &expected, &files.len().to_string()));
    }
    let workspace = context.get::<Workspace>()?;
    let mut texts = Vec::new();
    for (i, new) in files.iter().enumerate() {
        single_lines(&format!("files[{i}].lines"), &new.lines)?;
        let text = match &new.revision {
            Some(revision) => {
                let old = read_version(context, FileKind::File, &folder, &new.file, revision)?;
                joined(&new.lines, line_end(&old))
            }
            None => {
                refuse_present(workspace, &folder, &new.file)?;
                joined(&new.lines, "\n")
            }
        };
        check(&new.file, &text)?.map_err(|error| refused(error, &text).inside(&folder))?;
        texts.push((new.file.clone(), text.into_bytes()));
    }
    let old = workspace.open(&folder);
    let new = match workspace.open_changed_files(&folder, texts.clone()) {
        // Without the project, no command could repair anything.
        Err(error)
            if old.is_ok() && texts.iter().any(|(file, _)| file == ProjectSettings::FILE) =>
        {
            return Err(error);
        }
        new => new,
    };
    let (before, after) = (
        mistakes(workspace, &folder, old)?,
        mistakes(workspace, &folder, new)?,
    );
    let new = files.iter().zip(&texts).map(|(new, (name, text))| NewText {
        name,
        revision: new.revision.as_deref(),
        text,
    });
    workspace.write_all(&folder, &new.collect::<Vec<_>>())?;
    let names: Vec<&str> = texts.iter().map(|(file, _)| &**file).collect();
    let written = texts.iter().map(|(file, text)| {
        Ok(Written {
            version: Version::new(workspace, FileKind::File, &folder, file, text)?,
            file: format!("{folder}/{file}"),
        })
    });
    Ok(ChangedFiles {
        files: written.collect::<Result<_, Error>>()?,
        warnings: warnings(&folder, &names, &before, after),
    })
}

fn joined(lines: &[String], end: &str) -> String {
    lines.iter().flat_map(|line| [line, end]).collect()
}

#[derive(Deserialize, JsonSchema)]
struct EditFile {
    /// Name of the project's folder.
    folder: String,
    /// The file, such as menus/main.toml.
    file: String,
    /// The version that the line numbers are from, as read-file or the last change gave
    /// it. Refused if the file has changed since.
    revision: String,
    /// What to change. All line numbers are those of that version, whatever the other
    /// edits add or remove.
    #[schemars(length(min = 1, max = 1000))]
    edits: Vec<Edit>,
}

fn edit_file(context: &mut Context, input: EditFile) -> Result<Changed, Error> {
    let EditFile {
        folder,
        file,
        revision,
        edits,
    } = input;
    let old = read_version(context, FileKind::File, &folder, &file, &revision)?;
    few_enough(&edits)?;
    let text = apply(&old, edits)?.text;
    let workspace = context.get::<Workspace>()?;
    change(workspace, &folder, &file, &text, || {
        workspace.change(FileKind::File, &folder, &file, &revision, text.as_bytes())
    })
}

#[derive(Deserialize, JsonSchema)]
struct DeleteFile {
    /// Name of the project's folder.
    folder: String,
    /// The file, such as menus/main.toml, maps/cellar.map or groups/table.group.
    file: String,
    /// The version to delete, as read-file, read-map or the last change gave it. Refused if the
    /// file has changed since. A picture or a model has none.
    #[serde(default)]
    revision: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Deleted {
    /// The file that is gone.
    file: String,
    /// What worked in other files until now. At most 20.
    warnings: Vec<Warning>,
}

fn delete_file(context: &mut Context, input: DeleteFile) -> Result<Deleted, Error> {
    let DeleteFile {
        folder,
        file,
        revision,
    } = input;
    let workspace = context.get::<Workspace>()?;
    if is_made(&file) {
        return delete_made(workspace, folder, file);
    }
    let kind = any_kind("file", &file)?;
    let Some(revision) = revision else {
        let expected = "the version that read-file or read-map gave";
        return Err(wrong("revision", expected, "nothing"));
    };
    if kind == FileKind::Map && **workspace.open(&folder)?.settings.start_map.get_ref() == *file {
        return Err(Error::Failed {
            message: "can't be deleted, because it is the map that opens first".into(),
            file: Some(format!("{folder}/{file}")),
            line: None,
            fix: Some("name another start_map in isotope.toml first".into()),
        });
    }
    let before = mistakes(workspace, &folder, workspace.open(&folder))?;
    workspace.delete(kind, &folder, &file, &revision)?;
    let after = mistakes(workspace, &folder, workspace.open(&folder))?;
    Ok(Deleted {
        warnings: warnings(&folder, &[&file], &before, after),
        file: format!("{folder}/{file}"),
    })
}

/// Whether commands make such files without keeping versions of them: pictures and models.
fn is_made(file: &str) -> bool {
    let is_model = file.starts_with("models/") && file.ends_with(".glb");
    (is_model || file.ends_with(".png")) && Name::new(file).is_ok()
}

/// Deletes a picture, or a model that `import-models` made and can make again.
fn delete_made(workspace: &Workspace, folder: String, file: String) -> Result<Deleted, Error> {
    let refused = |message: &str, fix: &str| Error::Failed {
        message: message.into(),
        file: Some(format!("{folder}/{file}")),
        line: None,
        fix: Some(fix.into()),
    };
    let files = workspace.find_files(&folder)?;
    let settings = project::read_settings(&files).map_err(|error| error.inside(&folder))?;
    if settings.icon.as_deref() == Some(&*file) {
        let message = "can't be deleted, because it is the icon of the game";
        return Err(refused(message, "name another icon in isotope.toml first"));
    }
    if file.ends_with(".glb") && !crate::import::is_imported(&files, &file) {
        let message = "can't be deleted, because import-models did not make it";
        return Err(refused(message, "delete it yourself, outside of Isotope"));
    }
    let before = mistakes(workspace, &folder, workspace.open(&folder))?;
    workspace.delete_other(&folder, &file)?;
    let after = mistakes(workspace, &folder, workspace.open(&folder))?;
    Ok(Deleted {
        warnings: warnings(&folder, &[&file], &before, after),
        file: format!("{folder}/{file}"),
    })
}

/// Maps have commands of their own to read and undo them.
fn kind_of(file: &str) -> FileKind {
    match file.starts_with("groups/") {
        true => FileKind::Group,
        false => FileKind::File,
    }
}

/// For the commands that also take maps. `input` is the name of the one that holds `file`.
pub fn any_kind(input: &str, file: &str) -> Result<FileKind, Error> {
    let (kind, is_right, expected) = match file.split_once('/') {
        Some(("maps", _)) => (
            FileKind::Map,
            MapPath::new(file).is_some(),
            MapPath::EXPECTED,
        ),
        Some(("groups", _)) => (
            FileKind::Group,
            GroupPath::new(file).is_some(),
            GroupPath::EXPECTED,
        ),
        _ => (
            FileKind::File,
            FilePath::new(file).is_some(),
            "a map, a group or a file that list-files can list",
        ),
    };
    match is_right {
        true => Ok(kind),
        false => {
            let found: String = file.chars().take(60).collect();
            Err(wrong(input, expected, &format!("{found:?}")))
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct WhichFile {
    /// Name of the project's folder.
    folder: String,
    /// The file, such as menus/main.toml.
    file: String,
}

fn step(context: &mut Context, input: WhichFile, step: Step) -> Result<Changed, Error> {
    let WhichFile { folder, file } = input;
    let workspace = context.get::<Workspace>()?;
    let before = mistakes(workspace, &folder, workspace.open(&folder))?;
    let text = workspace.step(kind_of(&file), &folder, &file, step)?;
    let after = mistakes(workspace, &folder, workspace.open(&folder))?;
    changed(workspace, &folder, &file, &text, &before, after)
}

fn changed(
    workspace: &Workspace,
    folder: &str,
    file: &str,
    text: &[u8],
    before: &Mistakes,
    after: Mistakes,
) -> Result<Changed, Error> {
    Ok(Changed {
        version: Version::new(workspace, kind_of(file), folder, file, text)?,
        warnings: warnings(folder, &[file], before, after),
        file: format!("{folder}/{file}"),
    })
}

/// Lets `write` give the file this text, unless the game could not use it.
fn change(
    workspace: &Workspace,
    folder: &str,
    file: &str,
    text: &str,
    write: impl FnOnce() -> Result<(), Error>,
) -> Result<Changed, Error> {
    check(file, text)?.map_err(|error| refused(error, text).inside(folder))?;
    let old = workspace.open(folder);
    let new = match workspace.open_changed(folder, file, text.into()) {
        // Without the project, no command could repair anything.
        Err(error) if file == ProjectSettings::FILE && old.is_ok() => return Err(error),
        new => new,
    };
    let (before, after) = (
        mistakes(workspace, folder, old)?,
        mistakes(workspace, folder, new)?,
    );
    write()?;
    changed(workspace, folder, file, text.as_bytes(), &before, after)
}

/// Finds the mistakes that need no other file, with the readers of the game.
pub fn check(file: &str, text: &str) -> Result<Result<(), project::Error>, Error> {
    let bytes = text.as_bytes();
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let (folder, name) = file.split_once('/').unwrap_or(("", file));
    let checked = match folder {
        "menus" => named(name).and_then(|()| Menu::read(bytes).map(drop)),
        "controls" => named(name).and_then(|()| Controls::read(bytes).map(drop)),
        "texts" => named(name).and_then(|()| texts::TranslationFile::read(bytes).map(drop)),
        "materials" => of_maps::<Material>(name, bytes, &registry.take().unwrap_or_default()),
        "surfaces" => of_maps::<Surface>(name, bytes, &registry.take().unwrap_or_default()),
        "scripts" | "item-scripts" | "view-scripts" => script(file, text, &mut registry),
        _ if file == ProjectSettings::FILE => project::parse::<ProjectSettings>(bytes).map(drop),
        _ => GameSettings::read(bytes).map(drop),
    };
    Ok(checked.map_err(|error| project::Error {
        file: file.into(),
        ..error
    }))
}

fn mistake(message: String) -> project::Error {
    project::Error {
        file: String::new(),
        line: None,
        message,
        fix: Some("choose another name".into()),
    }
}

/// Whether other files can name this one.
fn named(name: &str) -> Result<(), project::Error> {
    match name.strip_suffix(".toml").and_then(ShortName::new) {
        Some(_) => Ok(()),
        None => Err(mistake(format!(
            "nothing can use a file with this name, because it needs {}",
            ShortName::EXPECTED
        ))),
    }
}

/// A material, or a surface, which has the name that a material gives it.
fn of_maps<T: Asset>(
    name: &str,
    bytes: &[u8],
    importers: &Importers,
) -> Result<(), project::Error> {
    let stem = name.strip_suffix(".toml").unwrap_or(name);
    if !Material::is_name(stem) {
        let kind = T::KIND;
        return Err(mistake(format!(
            "no map can use a {kind} with this name, which can only have letters, digits, `-` \
             and `_`"
        )));
    }
    match importers.import::<T>("toml", bytes) {
        None | Some(Ok(_)) => Ok(()),
        Some(Err(error)) => Err(mistake_in(name, assets::Error::Other(error))),
    }
}

/// Runs it once in its sandbox, as when the game starts.
fn script(file: &str, text: &str, registry: &mut Registry) -> Result<(), project::Error> {
    let languages: Languages = registry.take().unwrap_or_default();
    let only_this = vec![(file.into(), text.into())];
    let mistakes = match file.split_once('/') {
        Some(("view-scripts", _)) => ViewScripts::new(only_this, &languages, Default::default()).1,
        Some(("item-scripts", _)) => {
            ItemScripts::new(only_this, &languages, &[], Default::default()).1
        }
        _ => {
            let script = game_scripts::File {
                name: file.into(),
                source: text.into(),
                is_replaceable: false,
            };
            let mut types = EntityTypes::default();
            game_scripts::register(vec![script], languages, Default::default(), &mut types)
        }
    };
    let first = left_out_scripts(Vec::new(), mistakes).into_iter().next();
    first.map_or(Ok(()), Err)
}

/// What doesn't work in a project.
pub struct Mistakes {
    /// If not, the only mistake is the reason.
    opens: bool,
    all: Vec<project::Error>,
}

pub fn mistakes(
    workspace: &Workspace,
    folder: &str,
    project: Result<Project, Error>,
) -> Result<Mistakes, Error> {
    let project = match project {
        Ok(project) => project,
        Err(Error::Failed {
            message,
            file,
            line,
            fix,
        }) => {
            let reason = project::Error {
                file: file.unwrap_or_default(),
                line,
                message,
                fix,
            };
            return Ok(Mistakes {
                opens: false,
                all: vec![reason],
            });
        }
        Err(error) => return Err(error),
    };
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let maps = Maps {
        project: Some(project.clone()),
    };
    // Two scripts could define the same thing.
    let mut all = maps.entity_types(&mut registry).1;
    all.extend(workspace.mistakes(folder, project)?);
    let in_folder = |error: project::Error| error.inside(folder);
    Ok(Mistakes {
        opens: true,
        all: all.into_iter().map(in_folder).collect(),
    })
}

/// Those in these files, and those that are new in others.
pub fn warnings(folder: &str, files: &[&str], before: &Mistakes, after: Mistakes) -> Vec<Warning> {
    let is_here = |mistake: &project::Error| {
        let inside = mistake.file.strip_prefix(folder);
        let inside = inside.and_then(|file| file.strip_prefix('/'));
        inside.is_some_and(|file| files.contains(&file))
    };
    let mut found: Vec<project::Error> = Vec::new();
    for mistake in after.all {
        let is_wanted = !after.opens || is_here(&mistake) || !before.all.contains(&mistake);
        if is_wanted && !found.contains(&mistake) {
            found.push(mistake);
        }
    }
    found.sort_by_key(|mistake| !is_here(mistake));
    let found = found.into_iter().take(MAX_WARNINGS);
    found.map(Warning::from).collect()
}
