// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that read and change maps, line by line, so that all that nobody
//! asked to change stays as it was written. `files` does the same for other texts.

use crate::command_line::wrong;
use crate::edited::{Compared, Inserted, Line, Preview, compare};
use crate::maps::{load_parts, maps_of};
use commands::{Command, Context, Error};
use map_api::{MAX_FILE_BYTES, Map};
use project::{FileKind, Step, Warning, Workspace, revision};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Lines that `read-map` returns at once.
const MAX_LINES: usize = 1000;
const MAX_EDITS: usize = 1000;
/// Of a line that an error repeats.
const MAX_SHOWN: usize = 100;

pub fn commands() -> [Command; 6] {
    [
        Command::read_only(
            "list-maps",
            "Lists the maps of a project, or those of the engine itself.",
            list_maps,
        ),
        Command::read_only(
            "read-map",
            "Shows the lines of a map with their numbers: all, a range, or only those that contain \
             a text. Each line is one shape, light, entity or other statement; show-guide \
             explains them.",
            read_map,
        ),
        Command::changes_project(
            "create-map",
            "Adds a new map to a project. Refuses one with mistakes, and never replaces a file.",
            create_map,
        ),
        Command::changes_project(
            "edit-map",
            "Changes lines of a map: adds, replaces or removes them. Use it to write text yourself, \
             such as many new shapes or comments, and change-things to change what is there by \
             name or by a size. Makes all the edits or, if \
             the map would have a mistake, none. Says which problems of the entities and \
             textures are new or solved. only_try changes nothing and shows what would \
             happen. undo-map takes the edits back. compile-map finds the other problems, and \
             screenshot shows the map.",
            edit_map,
        ),
        Command::changes_project(
            "undo-map",
            "Takes back the last edit-map, change-things or place-group of a map, also one from before the \
             program was started. Can be repeated.",
            |context, input| step(context, input, Step::Undo),
        ),
        Command::changes_project(
            "redo-map",
            "Makes the last change again that undo-map took back.",
            |context, input| step(context, input, Step::Redo),
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct ListMaps {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct MapList {
    /// The map that opens first.
    start_map: String,
    /// All maps, sorted by name.
    maps: Vec<String>,
}

fn list_maps(context: &Context, input: ListMaps) -> Result<MapList, Error> {
    let maps = maps_of(context, input.folder.as_deref())?;
    let names = match (&maps.project, &input.folder) {
        (Some(project), Some(folder)) => {
            let names = project.map_names();
            names.map_err(|error| error.inside(folder))?
        }
        _ => content::map_names().map(String::from).collect(),
    };
    Ok(MapList {
        start_map: maps.start().into(),
        maps: names,
    })
}

#[derive(Deserialize, JsonSchema)]
struct ReadMap {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    #[serde(flatten)]
    which: WhichLines,
}

#[derive(Deserialize, JsonSchema)]
pub struct WhichLines {
    /// The first line to show.
    #[serde(default = "one")]
    #[schemars(range(min = 1))]
    from: usize,
    /// The last line to show. The end of the file unless given.
    #[serde(default)]
    #[schemars(range(min = 1))]
    to: Option<usize>,
    /// Shows only lines with this text in them, such as entity or crate. Capital and small
    /// letters count as the same.
    #[serde(default)]
    contains: String,
}

fn one() -> usize {
    1
}

#[derive(Serialize, JsonSchema)]
struct MapLines {
    /// The map.
    map: String,
    #[serde(flatten)]
    lines: Lines,
}

#[derive(Serialize, JsonSchema)]
pub struct Lines {
    /// Names this version of the file, for the command that edits it.
    revision: String,
    /// How many lines the whole file has.
    line_count: usize,
    /// The lines that were asked for.
    lines: Vec<Line>,
    /// Where to read on, if there were more than 1000 lines.
    next: Option<usize>,
    /// Why no line is shown, if none is: which file and lines were searched for which text.
    #[serde(skip_serializing_if = "Option::is_none")]
    none_because: Option<String>,
}

fn read_map(context: &Context, input: ReadMap) -> Result<MapLines, Error> {
    let maps = maps_of(context, input.folder.as_deref())?;
    let name = input.map.unwrap_or_else(|| maps.start().into());
    let file = in_folder(input.folder.as_deref(), &name);
    let bytes = maps.read(&name).map_err(|error| match &input.folder {
        Some(folder) => error.inside(folder),
        None => error,
    })?;
    let lines = lines(&file, &bytes, &input.which)?;
    Ok(MapLines { map: file, lines })
}

pub fn lines(file: &str, bytes: &[u8], which: &WhichLines) -> Result<Lines, Error> {
    let text = as_text(file, bytes)?;
    let to = which.to.unwrap_or(usize::MAX);
    let mut found = text.lines().enumerate().map(|(i, text)| Line {
        line: i + 1,
        text: text.into(),
    });
    let contains = which.contains.to_lowercase();
    let wanted = |line: &Line| {
        (which.from..=to).contains(&line.line) && line.text.to_lowercase().contains(&contains)
    };
    let mut found = found.by_ref().filter(wanted);
    let lines: Vec<Line> = found.by_ref().take(MAX_LINES).collect();
    let line_count = text.lines().count();
    let none_because = lines.is_empty().then(|| {
        let last = to.min(line_count);
        if which.from > line_count {
            format!("{file} has only {line_count} lines")
        } else if which.from > to {
            format!("from ({}) is after to ({to})", which.from)
        } else if contains.is_empty() {
            format!("lines {} to {last} of {file} are empty", which.from)
        } else {
            format!(
                "none of the lines {} to {last} of {file} contains {:?}. A text is searched \
                 as it is written, with its spaces, and several words only match next to each \
                 other",
                which.from, which.contains
            )
        }
    });
    Ok(Lines {
        lines,
        next: found.next().map(|line| line.line),
        revision: revision(bytes),
        line_count,
        none_because,
    })
}

fn in_folder(folder: Option<&str>, file: &str) -> String {
    match folder {
        Some(folder) => format!("{folder}/{file}"),
        None => file.into(),
    }
}

fn as_text<'a>(file: &str, bytes: &'a [u8]) -> Result<&'a str, Error> {
    std::str::from_utf8(bytes).map_err(|_| Error::Failed {
        message: "the file is not UTF-8 text".into(),
        file: Some(file.into()),
        line: None,
        fix: None,
    })
}

#[derive(Deserialize, JsonSchema)]
struct CreateMap {
    /// Name of the project's folder.
    folder: String,
    /// The new map, such as maps/cellar.map.
    map: String,
    /// Its lines. The first is: isotope-map 1. A map needs at least one spawn
    /// above a floor.
    #[schemars(length(min = 1))]
    lines: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct Changed {
    /// The map.
    map: String,
    #[serde(flatten)]
    version: Version,
}

fn changed(workspace: &Workspace, folder: &str, map: &str, text: &[u8]) -> Result<Changed, Error> {
    Ok(Changed {
        map: in_folder(Some(folder), map),
        version: Version::new(workspace, FileKind::Map, folder, map, text)?,
    })
}

#[derive(Serialize, JsonSchema)]
pub struct Version {
    /// Names the version that it has now, for the next change.
    revision: String,
    /// How many lines it has now.
    line_count: usize,
    /// How many changes can be taken back.
    can_undo: usize,
    /// How many changes can be made again.
    can_redo: usize,
}

impl Version {
    /// `text` is what the file says now.
    pub fn new(
        workspace: &Workspace,
        kind: FileKind,
        folder: &str,
        name: &str,
        text: &[u8],
    ) -> Result<Self, Error> {
        let (can_undo, can_redo) = workspace.steps(kind, folder, name)?;
        Ok(Self {
            revision: revision(text),
            line_count: String::from_utf8_lossy(text).lines().count(),
            can_undo,
            can_redo,
        })
    }
}

fn create_map(context: &mut Context, input: CreateMap) -> Result<Changed, Error> {
    let CreateMap { folder, map, lines } = input;
    let workspace = context.get::<Workspace>()?;
    workspace.open(&folder)?;
    single_lines("lines", &lines)?;
    let text = lines.join("\n") + "\n";
    check(context, &folder, &map, &text)?;
    workspace.create(FileKind::Map, &folder, &map, text.as_bytes())?;
    changed(workspace, &folder, &map, text.as_bytes())
}

#[derive(Deserialize, JsonSchema)]
struct EditMap {
    /// Name of the project's folder.
    folder: String,
    /// The map, such as maps/start.map.
    map: String,
    /// The version that the line numbers are from, as read-map or the last
    /// change gave it. Refused if the map has changed since.
    revision: String,
    /// What to change. All line numbers are those of that version, whatever
    /// the other edits add or remove.
    #[schemars(length(min = 1, max = 1000))]
    edits: Vec<Edit>,
    /// Changes nothing, and only says what the edits would do.
    #[serde(default)]
    only_try: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct Edited {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// Where the new lines are. Edits that only remove lines are left out.
    inserted: Vec<Inserted>,
    /// What would change. Only there with only_try.
    #[serde(skip_serializing_if = "Option::is_none")]
    preview: Option<Preview>,
}

/// What every change of a map tells, whoever chose its lines.
#[derive(Serialize, JsonSchema)]
pub struct Outcome {
    #[serde(flatten)]
    changed: Changed,
    /// Whether the map was changed. Not if only_try was given.
    written: bool,
    /// Problems with entities and textures that the map did not have before, with
    /// their new lines. Only the first 20 of the entities are compared.
    warnings: Vec<Warning>,
    /// Problems that it had before and no longer has, with their old lines.
    solved: Vec<Warning>,
}

#[derive(Deserialize, JsonSchema)]
pub struct Edit {
    /// The first line to change. New lines come before it if none is removed.
    /// One more than the map has lines adds to its end.
    #[schemars(range(min = 1))]
    pub line: usize,
    /// How many lines to remove, starting there.
    #[serde(default)]
    pub remove: usize,
    /// The lines to put there.
    #[serde(default)]
    pub insert: Vec<String>,
}

fn edit_map(context: &mut Context, input: EditMap) -> Result<Edited, Error> {
    let EditMap {
        folder,
        map,
        revision,
        edits,
        only_try,
    } = input;
    few_enough(&edits)?;
    let old = read_version(context, FileKind::Map, &folder, &map, &revision)?;
    change(context, &folder, &map, &old, edits, only_try)
}

/// The text of a file, if it still has this revision. The numbers of lines of another
/// version could fit by chance.
pub fn read_version(
    context: &Context,
    kind: FileKind,
    folder: &str,
    name: &str,
    wanted: &str,
) -> Result<String, Error> {
    let old = context.get::<Workspace>()?.read(kind, folder, name)?;
    let file = in_folder(Some(folder), name);
    let kind = kind.name();
    if revision(&old) != wanted {
        return Err(Error::Failed {
            message: format!("the {kind} has changed since this revision"),
            file: Some(file),
            line: None,
            fix: Some(format!("read it again with read-{kind}")),
        });
    }
    Ok(as_text(&file, &old)?.into())
}

/// Makes all the edits in a map with the text `old`, or none. With `only_try`, says what
/// they would do instead.
pub fn change(
    context: &Context,
    folder: &str,
    map: &str,
    old: &str,
    edits: Vec<Edit>,
    only_try: bool,
) -> Result<Edited, Error> {
    let applied = apply(old, edits)?;
    let new = check(context, folder, map, &applied.text)?;
    let before = parse(context, folder, map, old)?;
    let Compared { new, solved } = compare(context, folder, map, before, &new, &applied)?;
    let workspace = context.get::<Workspace>()?;
    let mut now = old;
    if !only_try {
        now = &applied.text;
        let old = revision(old.as_bytes());
        workspace.change(FileKind::Map, folder, map, &old, now.as_bytes())?;
    }
    Ok(Edited {
        outcome: Outcome {
            changed: changed(workspace, folder, map, now.as_bytes())?,
            written: !only_try,
            warnings: new,
            solved,
        },
        inserted: applied.inserted(),
        preview: only_try.then(|| applied.preview(old)),
    })
}

/// A text after edits.
pub struct Applied {
    pub text: String,
    /// One for each edit, in the order of the text.
    pub parts: Vec<Part>,
}

/// Which lines of the new text took the place of which old ones. The first line is 0.
pub struct Part {
    /// Its place among the edits.
    pub edit: usize,
    pub old: Range<usize>,
    pub new: Range<usize>,
}

pub fn few_enough(edits: &[Edit]) -> Result<(), Error> {
    match edits.len() > MAX_EDITS {
        true => {
            let expected = format!("at most {MAX_EDITS} edits");
            Err(wrong("edits", &expected, &edits.len().to_string()))
        }
        false => Ok(()),
    }
}

/// Leaves every other line as it is, with its end.
pub fn apply(text: &str, edits: Vec<Edit>) -> Result<Applied, Error> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let end = line_end(text);
    let mut placed: Vec<(usize, Range<usize>, Vec<String>)> = Vec::new();
    for (i, edit) in edits.into_iter().enumerate() {
        single_lines(&format!("edits[{i}].insert"), &edit.insert)?;
        if edit.remove == 0 && edit.insert.is_empty() {
            let expected = "lines to remove or to insert";
            return Err(wrong(&format!("edits[{i}]"), expected, "neither"));
        }
        let start = edit.line.saturating_sub(1);
        let stop = start.saturating_add(edit.remove);
        if start > lines.len() || stop > lines.len() {
            let expected = format!("lines of the file, which has {}", lines.len());
            let found = format!("line {} and {} to remove", edit.line, edit.remove);
            return Err(wrong(&format!("edits[{i}]"), &expected, &found));
        }
        placed.push((i, start..stop, edit.insert));
    }
    // In the order they were given if they add to the same place.
    placed.sort_by_key(|(_, range, _)| (range.start, range.end));
    let mut new = String::with_capacity(text.len());
    let mut parts = Vec::new();
    let (mut done, mut count) = (0, 0);
    for (edit, old, insert) in placed {
        if old.start < done {
            let expected = "a line that no other edit removes";
            let found = format!("line {}", old.start + 1);
            return Err(wrong(&format!("edits[{edit}].line"), expected, &found));
        }
        new.extend(lines[done..old.start].iter().copied());
        count += old.start - done;
        let first = count;
        for line in insert {
            if !new.is_empty() && !new.ends_with('\n') {
                new += end;
            }
            new += &line;
            new += end;
            count += 1;
        }
        done = old.end;
        let new = first..count;
        parts.push(Part { edit, old, new });
    }
    new.extend(lines[done..].iter().copied());
    Ok(Applied { text: new, parts })
}

/// How the first line ends.
pub fn line_end(text: &str) -> &'static str {
    match text.split_inclusive('\n').next() {
        Some(first) if first.ends_with("\r\n") => "\r\n",
        _ => "\n",
    }
}

pub fn single_lines(field: &str, lines: &[String]) -> Result<(), Error> {
    match lines.iter().position(|line| line.contains(['\n', '\r'])) {
        Some(i) => {
            let field = format!("{field}[{i}]");
            Err(wrong(&field, "one line", "a text with several lines"))
        }
        None => Ok(()),
    }
}

/// Refuses a map that the game could not open.
fn check(context: &Context, folder: &str, map: &str, text: &str) -> Result<Read, Error> {
    if text.len() > MAX_FILE_BYTES {
        return Err(Error::failed("the map would be too large"));
    }
    parse(context, folder, map, text)?.map_err(|mut error| {
        error = refused(error, text);
        // It is a line of the changed map, which nobody can read.
        error.line = None;
        error.inside(folder).into()
    })
}

/// A map, and why some of its models are left out.
pub type Read = (Map, Vec<project::Error>);

/// Reads a map as the game does.
fn parse(
    context: &Context,
    folder: &str,
    map: &str,
    text: &str,
) -> Result<Result<Read, project::Error>, Error> {
    let (maps, mut registry) = match load_parts(context, Some(folder)) {
        // Maps can be repaired in a project that doesn't open, but nobody finds its models.
        Err(Error::Failed { .. }) => load_parts(context, None)?,
        parts => parts?,
    };
    let format = registry.take().map_err(Error::failed)?;
    let physics = registry.take().map_err(Error::failed)?;
    let assets = maps.assets(registry.take().unwrap_or_default());
    let bytes = text.as_bytes();
    Ok(content::parse(format, physics, &assets, map, bytes))
}

/// Says why a file would not work with this text.
pub fn refused(mut error: project::Error, text: &str) -> project::Error {
    let line = error.line.and_then(|line| text.lines().nth(line - 1));
    if let Some(line) = line {
        let shown: String = line.chars().take(MAX_SHOWN).collect();
        error.message += &format!(", in the line: {shown}");
    }
    error.message = format!("nothing was changed: {}", error.message);
    error
}

#[derive(Deserialize, JsonSchema)]
struct WhichMap {
    /// Name of the project's folder.
    folder: String,
    /// The map, such as maps/start.map.
    map: String,
}

fn step(context: &mut Context, input: WhichMap, step: Step) -> Result<Changed, Error> {
    let WhichMap { folder, map } = input;
    let workspace = context.get::<Workspace>()?;
    let text = workspace.step(FileKind::Map, &folder, &map, step)?;
    changed(workspace, &folder, &map, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(line: usize, remove: usize, insert: &[&str]) -> Edit {
        let insert = insert.iter().map(|line| line.to_string()).collect();
        Edit {
            line,
            remove,
            insert,
        }
    }

    #[test]
    fn edits_use_the_old_numbers_and_keep_everything_else() {
        let text = "a  # why\r\nb\r\n\r\nc\r\nd";
        let edits = vec![
            edit(6, 0, &["e"]),
            edit(1, 0, &["0"]),
            edit(2, 1, &["B", "BB"]),
            edit(4, 1, &[]),
            edit(1, 0, &["1"]),
        ];
        let new = apply(text, edits).unwrap();
        assert_eq!(new.text, "0\r\n1\r\na  # why\r\nB\r\nBB\r\n\r\nd\r\ne\r\n");
    }

    #[test]
    fn edits_that_make_no_sense_are_refused() {
        for edits in [
            vec![edit(4, 0, &["x"])],
            vec![edit(2, 2, &[])],
            vec![edit(usize::MAX, usize::MAX, &[])],
            vec![edit(1, 0, &[])],
            vec![edit(1, 0, &["x\ny"])],
            vec![edit(1, 2, &[]), edit(2, 1, &["x"])],
            vec![edit(1, 2, &[]), edit(2, 0, &["x"])],
        ] {
            let refused = matches!(apply("a\nb\n", edits), Err(Error::InvalidInput { .. }));
            assert!(refused);
        }
    }

    #[test]
    fn lines_matches_case_insensitively_and_explains_empty_results() {
        let map = b"isotope-map 1\nspawn at 0 0 0\npath loop  at 0 0 0  at 10 0 0\n";
        let find = |from, to, contains: &str| {
            lines(
                "game/maps/start.map",
                map,
                &WhichLines {
                    from,
                    to,
                    contains: contains.into(),
                },
            )
            .unwrap()
        };
        for needle in ["path", "PATH", "Loop"] {
            let found = find(1, None, needle);
            assert_eq!(found.lines.len(), 1, "{needle}");
            assert_eq!(found.lines[0].line, 3, "{needle}");
            assert!(found.none_because.is_none(), "{needle}");
        }
        let missing = find(1, Some(2), "path");
        assert!(missing.lines.is_empty());
        let why = missing.none_because.unwrap();
        assert!(
            why.contains("1 to 2") && why.contains("game/maps/start.map") && why.contains("path"),
            "{why}"
        );

        let past_end = find(10, None, "");
        assert_eq!(
            past_end.none_because.as_deref(),
            Some("game/maps/start.map has only 3 lines")
        );

        let reversed = find(3, Some(1), "path");
        assert_eq!(
            reversed.none_because.as_deref(),
            Some("from (3) is after to (1)")
        );
    }
}
