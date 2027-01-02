// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reads the examples in the documentation with the readers of the programs, and follows
//! its links. Nothing is run but scripts, once, as when a game starts.
//!
//! A block of code is fenced, or indented by 4 spaces. Its language or its first line says
//! what it is. Other blocks, such as Rust or what a program prints, are not checked.

use commands::{Commands, Error};
use game_scripts::File;
use isotope_editor::agents::setup;
use isotope_editor::command_line::{self, Asked};
use item_scripts::ItemScripts;
use map_api::{Map, MapError};
use project::ProjectSettings;
use script_api::Languages;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, TableLike};
use view_scripts::ViewScripts;
use world::{EntityTypes, World};

struct Page {
    path: PathBuf,
    /// From the root of the repository.
    name: String,
    text: String,
}

struct Block<'a> {
    page: &'a Page,
    /// Where its text starts.
    line: usize,
    /// After a fence.
    language: Option<&'a str>,
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Luau,
    Map,
    Toml,
    Json,
    Other,
}

/// What is wrong, and where in the example if that is known, counted from 1.
type Checked = Result<(), (Option<usize>, String)>;

/// Collects all mistakes, and how many examples of each kind there were.
#[derive(Default)]
struct Report {
    mistakes: Vec<String>,
    counts: BTreeMap<&'static str, usize>,
}

impl Report {
    fn add(&mut self, kind: &'static str, page: &Page, line: usize, checked: Checked) {
        *self.counts.entry(kind).or_default() += 1;
        if let Err((inside, message)) = checked {
            let line = line + inside.unwrap_or(1).max(1) - 1;
            self.mistakes
                .push(format!("{}, line {line}: {message}", page.name));
        }
    }

    /// `least` has how many examples there are at least. With fewer, this test no longer
    /// finds them.
    fn finish(self, least: &[(&str, usize)]) {
        let Self { mistakes, counts } = self;
        assert!(mistakes.is_empty(), "\n{}\n", mistakes.join("\n"));
        for (kind, least) in least {
            let count = counts.get(kind).copied().unwrap_or_default();
            assert!(count >= *least, "only {count} of {kind}: {counts:?}");
        }
    }
}

/// All pages for people.
fn pages() -> Vec<Page> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files = fs::read_dir(root.join("docs")).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    let names = names.filter(|name| name.ends_with(".md"));
    let mut names: Vec<_> = names.map(|name| format!("docs/{name}")).collect();
    names.extend(["README.md".into(), "AGENTS.md".into()]);
    names.sort();
    let pages = names.into_iter().map(|name| {
        let path = root.join(&name);
        let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        Page { path, name, text }
    });
    pages.collect()
}

/// Those with examples that no other test reads: the lists of functions have their own.
fn pages_with_examples() -> Vec<Page> {
    let mut pages = pages();
    pages.retain(|page| !page.name.ends_with("-functions.md"));
    pages
}

fn blocks(page: &Page) -> Vec<Block<'_>> {
    let mut blocks = Vec::new();
    let mut lines = page.text.lines().enumerate().peekable();
    let mut is_after_empty = true;
    while let Some((i, line)) = lines.next() {
        let mut language = None;
        let mut code = Vec::new();
        let mut start = i + 1;
        if let Some(name) = line.trim_start().strip_prefix("```") {
            language = Some(name.trim());
            start += 1;
            let is_inside = |line: &str| !line.trim_start().starts_with("```");
            while let Some((_, line)) = lines.next_if(|(_, line)| is_inside(line)) {
                code.push(line);
            }
            lines.next();
        } else if is_after_empty && line.starts_with("    ") {
            code.push(line);
            let is_inside = |line: &str| line.is_empty() || line.starts_with("    ");
            while let Some((_, line)) = lines.next_if(|(_, line)| is_inside(line)) {
                code.push(line);
            }
        }
        // In a list, all of it is further to the right.
        let filled = code.iter().filter(|line| !line.trim().is_empty());
        let spaces = filled.map(|line| line.len() - line.trim_start_matches(' ').len());
        let spaces = spaces.min().unwrap_or_default();
        let code = code.iter().map(|line| line.get(spaces..).unwrap_or(""));
        let text = code.collect::<Vec<_>>().join("\n");
        is_after_empty = line.is_empty() || text.ends_with('\n');
        if !text.is_empty() {
            blocks.push(Block {
                page,
                line: start,
                language,
                text,
            });
        }
    }
    blocks
}

impl Block<'_> {
    fn kind(&self) -> Kind {
        match self.language {
            Some("luau") => return Kind::Luau,
            Some("toml") => return Kind::Toml,
            Some("json") => return Kind::Json,
            None | Some("" | "text") => {}
            Some(_) => return Kind::Other,
        }
        let mut lines = self.text.lines();
        let first = lines.find(|line| !line.is_empty() && !line.starts_with('#'));
        let first = first.unwrap_or_default();
        let word = first.split_whitespace().next().unwrap_or_default();
        let starts_with = |starts: &[&str]| starts.iter().any(|start| first.starts_with(start));
        let is_name = |text: &str| {
            let text = text.trim_matches('"');
            !text.is_empty() && !text.contains(['"', '(', '=']) && !text.starts_with("let ")
        };
        if ["isotope-map", "isotope-group", "entity"].contains(&word)
            || map_text::statement(word).is_some()
        {
            Kind::Map
        } else if starts_with(&["entity_type(", "function ", "local "]) {
            Kind::Luau
        } else if first == "{"
            || starts_with(&["{ \""])
            || first.contains("\": ") && word.starts_with('"')
        {
            Kind::Json
        } else if starts_with(&["["])
            || first
                .split_once(" = ")
                .is_some_and(|(name, _)| is_name(name))
        {
            Kind::Toml
        } else {
            Kind::Other
        }
    }
}

/// A command in a shell. What follows a `#` is a comment, and a text between quotes can go
/// over several lines. Returns nothing if the quotes don't end.
fn words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\n' => break,
            '#' if word.is_none() => break,
            '\'' | '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match letters.next()? {
                        end if end == letter => break,
                        inside => word.push(inside),
                    }
                }
            }
            ' ' => words.extend(word.take()),
            other => word.get_or_insert_default().push(other),
        }
    }
    words.extend(word);
    Some(words)
}

/// One of the programs of Isotope and what it gets, if this starts one.
fn call(words: &[String]) -> Option<(&str, &[String])> {
    let variables = words.iter().take_while(|word| {
        let name = word.split_once('=').map(|(name, _)| name);
        name.is_some_and(|name| name.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
    });
    let words = &words[variables.count()..];
    let (program, args) = match words {
        [cargo, run, ..] if cargo == "cargo" && run == "run" => {
            let at = words.iter().position(|word| word == "-p")?;
            let end = words.iter().position(|word| word == "--");
            let args = end.map_or(&[][..], |end| &words[end + 1..]);
            (words.get(at + 1)?, args)
        }
        [program, args @ ..] => (program, args),
        [] => return None,
    };
    let program = program
        .trim_start_matches("./")
        .trim_start_matches(".\\")
        .trim_end_matches(".exe");
    Some(match program {
        "isotope-editor" | "isotope_editor" => ("editor", args),
        "isotope-game" | "isotope_game" => ("game", args),
        "isotope-server" | "isotope_server" => ("server", args),
        _ => return None,
    })
}

fn editor_commands() -> Commands {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let mut commands = isotope_editor::commands(&mut registry).unwrap();
    for command in [
        isotope_editor::play_map::play_map(),
        isotope_editor::play_map::join_play_map(),
        setup::show_agent_setup(),
        setup::connect_claude_code(setup::Programs::installed),
    ] {
        commands.register(command).unwrap();
    }
    commands
}

fn check_call(commands: &Commands, program: &str, args: &[String]) -> Checked {
    let wrong = |error: Error| (None, error.to_string());
    let source = match program {
        "editor" => {
            // What is in the file is not known here. `guide.rs` of the game runs these.
            if let [name, .., redirect, _] = args
                && redirect == "<"
            {
                let known = commands.get(name).map(drop);
                return known.ok_or_else(|| (None, format!("there is no command {name}")));
            }
            let asked = command_line::parse(args.to_vec(), commands, std::io::empty());
            return match asked.map_err(wrong)? {
                Asked::Run(request) => commands
                    .check(&request.command, &request.input)
                    .map_err(wrong),
                _ => Ok(()),
            };
        }
        // These read their arguments in the program itself, where no test can call it.
        "game" => include_str!("../../isotope_game/src/main.rs"),
        _ => concat!(
            include_str!("../../isotope_server/src/options.rs"),
            include_str!("../../isotope_server/src/main.rs"),
            include_str!("../../isotope_server/src/remote.rs"),
        ),
    };
    let mut options = args.iter().filter(|arg| arg.starts_with("--"));
    match options.find(|option| !source.contains(&format!("\"{option}\""))) {
        Some(option) => Err((None, format!("isotope-{program} has no option {option}"))),
        None => Ok(()),
    }
}

#[test]
fn the_programs_understand_every_command() {
    let commands = editor_commands();
    let mut report = Report::default();
    for page in pages_with_examples() {
        let blocks = blocks(&page).into_iter();
        for block in blocks.filter(|block| block.kind() == Kind::Other) {
            let mut rest = &*block.text;
            for (i, line) in block.text.lines().enumerate() {
                let words = words(rest);
                rest = rest.get(line.len() + 1..).unwrap_or_default();
                let checked = match words.as_deref().map(call) {
                    Some(Some((program, args))) => check_call(&commands, program, args),
                    None if line.contains("isotope") => Err((None, "a quote doesn't end".into())),
                    _ => continue,
                };
                report.add("commands", &page, block.line + i, checked);
            }
        }
        for (i, code) in spans(&page) {
            let words = words(code).unwrap_or_default();
            let Some((program, args)) = call(&words) else {
                continue;
            };
            let checked = match args {
                // Only the name of the program.
                [] => continue,
                // Such as `isotope-editor COMMAND --help`, for any command.
                [name, ..] if name.chars().all(|c| c.is_ascii_uppercase()) => continue,
                // Only its name, so what it needs is not there.
                [name] if program == "editor" && !name.starts_with('-') => {
                    let known = commands.get(name).map(drop);
                    known.ok_or_else(|| (None, format!("there is no command {name}")))
                }
                _ => check_call(&commands, program, args),
            };
            report.add("commands in a sentence", &page, i, checked);
        }
    }
    report.finish(&[("commands", 70), ("commands in a sentence", 15)]);
}

/// What is between backticks in the lines with text, with the numbers of these.
fn spans(page: &Page) -> Vec<(usize, &str)> {
    let lines = prose(page).into_iter();
    let spans = lines.flat_map(|(i, line)| line.split('`').skip(1).step_by(2).map(move |s| (i, s)));
    spans.collect()
}

/// The lines outside of fences, with their numbers.
fn prose(page: &Page) -> Vec<(usize, &str)> {
    let mut is_code = false;
    let lines = page.text.lines().enumerate().filter(|(_, line)| {
        let is_fence = line.trim_start().starts_with("```");
        is_code ^= is_fence;
        !is_code && !is_fence
    });
    lines.map(|(i, line)| (i + 1, line)).collect()
}

/// Loads a script in its sandbox, and adds the type of entity that it defines, if any.
fn check_script(text: &str, languages: &Languages, types: &mut EntityTypes) -> Checked {
    let file = || vec![("example.luau".to_string(), text.to_string())];
    let has = |function: &str| text.lines().any(|line| line.starts_with(function));
    let mistakes = if has("function draw(") {
        ViewScripts::new(file(), languages, Default::default()).1
    } else if has("function step(") {
        ItemScripts::new(file(), languages, &[], Default::default()).1
    } else {
        // All on the same line, so that the lines keep their numbers.
        let source = if has("entity_type(") {
            text.into()
        } else if has("function ") {
            format!("entity_type('example', 'Only a part') {text}")
        } else {
            format!("entity_type('example', 'Only a part') function tick() {text}\nend")
        };
        let script = File {
            name: "example.luau".into(),
            source,
            is_replaceable: false,
        };
        let mut own = EntityTypes::default();
        let add = |types: &mut EntityTypes| {
            let script = vec![script.clone()];
            game_scripts::register(script, languages.clone(), Default::default(), types)
        };
        let mistakes = add(&mut own);
        // Several pages can have the same one.
        add(types);
        mistakes
    };
    match mistakes.into_iter().next() {
        Some(mistake) => Err((mistake.line, mistake.to_string())),
        None => Ok(()),
    }
}

/// Reads a map, a group, or a part of a map.
fn check_map(block: &Block, types: &EntityTypes) -> Checked {
    let wrong = |error: MapError| {
        let fix = error.fix.map(|fix| format!("; {fix}"));
        (error.line, error.message + &fix.unwrap_or_default())
    };
    let text = &block.text;
    if text.starts_with("isotope-group") {
        let group = shape_tools::Group::read(text.as_bytes(), map_text::FORMAT);
        return check_entities(block, group.map_err(wrong)?.map(), types);
    }
    let before = match text.starts_with("isotope-map") {
        true => "",
        false => "isotope-map 1\nspawn at 0 0 0\n",
    };
    let map = map_text::parse(format!("{before}{text}").as_bytes()).map_err(wrong);
    let checked = map.and_then(|map| check_entities(block, &map, types));
    checked.map_err(|(line, message)| (after(before, line), message))
}

/// The line in an example that has this line after `before`.
fn after(before: &str, line: Option<usize>) -> Option<usize> {
    line.map(|line| line.saturating_sub(before.lines().count()))
}

fn check_entities(block: &Block, map: &Map, types: &EntityTypes) -> Checked {
    let mut world = World::new(types.clone(), isotope_editor::play::TICK);
    let skipped = game_server::create_entities(&mut world, map);
    let wrong = skipped
        .first
        .into_iter()
        .find(|warning| match warning.error {
            // A part of a map can name what is not in it.
            world::Error::UnknownTarget { .. } | world::Error::UnknownPath { .. } => false,
            // With a fence, it can be for the scripts of a game that the page describes.
            world::Error::UnknownType(_) => block.language.is_none(),
            _ => true,
        });
    match wrong {
        Some(wrong) => Err((map.entities[wrong.entity].line, wrong.error.to_string())),
        None => Ok(()),
    }
}

#[test]
fn scripts_load_and_maps_open() {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let languages: Languages = registry.take().unwrap();
    let mut types: EntityTypes = registry.take().unwrap();
    let pages = pages_with_examples();
    let blocks: Vec<_> = pages.iter().flat_map(blocks).collect();
    let mut report = Report::default();
    // First, because maps use the types of entities that they define.
    for block in blocks.iter().filter(|block| block.kind() == Kind::Luau) {
        let checked = check_script(&block.text, &languages, &mut types);
        report.add("scripts", block.page, block.line, checked);
    }
    for block in blocks.iter().filter(|block| block.kind() == Kind::Map) {
        report.add("maps", block.page, block.line, check_map(block, &types));
    }
    report.finish(&[("scripts", 20), ("maps", 25)]);
}

/// The scripts of the projects that tests play.
fn scripts_of_tests() -> Vec<Page> {
    let projects = Path::new(env!("CARGO_MANIFEST_DIR")).join("../isotope_game/tests/projects");
    let inside = |dir: PathBuf| {
        let files = dir.is_dir().then(|| fs::read_dir(dir).unwrap());
        files.into_iter().flatten().map(|file| file.unwrap().path())
    };
    let files = inside(projects)
        .flat_map(inside)
        .flat_map(inside)
        .filter(|path| path.extension().is_some_and(|ending| ending == "luau"));
    let pages = files.map(|path| {
        let text = fs::read_to_string(&path).unwrap();
        let name = path.display().to_string();
        Page { path, name, text }
    });
    pages.collect()
}

/// A false alarm here would also be one in many games.
#[test]
fn scripts_call_only_what_exists() {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let languages: Languages = registry.take().unwrap();
    let mut known = Vec::new();
    known.extend_from_slice(game_scripts::functions().list());
    known.extend_from_slice(item_scripts::functions().list());
    known.extend_from_slice(view_scripts::functions().list());
    let mut report = Report::default();
    let mut check = |kind, page: &Page, line, text: &str| {
        for call in languages.calls("example.luau", text) {
            let is_known = known.iter().any(|known| known.name == call.function);
            let wrong = (Some(call.line), format!("no function {}", call.function));
            report.add(kind, page, line, is_known.then_some(()).ok_or(wrong));
        }
    };
    for page in pages() {
        let blocks = blocks(&page).into_iter();
        for block in blocks.filter(|block| block.kind() == Kind::Luau) {
            check("calls in examples", &page, block.line, &block.text);
        }
    }
    for script in scripts_of_tests() {
        check("calls in tests", &script, 1, &script.text);
    }
    report.finish(&[("calls in examples", 200), ("calls in tests", 100)]);
}

/// Some settings of `isotope.toml` that no other file has.
const PROJECT: [&str; 8] = [
    "start_map",
    "start_menu",
    "play",
    "packages",
    "model_types",
    "language",
    "icon",
    "console",
];

/// What every project has.
const NEEDED: [(&str, &str); 6] = [
    ("format", "1"),
    ("name", "'Example'"),
    ("version", "'1.0.0'"),
    ("author", "'Ada'"),
    ("license", "'MIT'"),
    ("start_map", "'maps/start.map'"),
];

/// Reads a text with the reader for the file that has such names. All files refuse names
/// that they don't know, so a mistake in one is found as long as another one is right.
fn check_toml(text: &str) -> (&'static str, Checked) {
    let document: DocumentMut = match text.parse() {
        Ok(document) => document,
        Err(error) => return ("other TOML", Err((None, error.to_string()))),
    };
    let has = |names: &[&str]| names.iter().any(|name| document.contains_key(name));
    let tables = || document.iter().filter_map(|(_, item)| item.as_table_like());
    let tables_have = |names: &[&str]| {
        tables().any(|table: &dyn TableLike| names.iter().any(|name| table.contains_key(name)))
    };
    // What a whole file also needs.
    let mut before = String::new();
    let whole = |before: &str| format!("{before}{text}").into_bytes();
    let bytes = text.as_bytes();
    let (kind, result) = if has(&["panels"]) {
        if !document["panels"].is_array_of_tables() {
            before = "[[panels]]\n".into();
        }
        ("menus", menus::Menu::read(&whole(&before)).map(drop))
    } else if has(&["style"]) {
        let menu = menus::Menu::read(format!("{text}\n[[panels]]").as_bytes());
        ("menus", menu.map(drop))
    } else if tables_have(&["keys", "does", "request"]) {
        ("controls", controls::Controls::read(bytes).map(drop))
    } else if has(&PROJECT) {
        for (name, value) in NEEDED.iter().filter(|(name, _)| !has(&[name])) {
            before += &format!("{name} = {value}\n");
        }
        let settings = project::parse::<ProjectSettings>(&whole(&before));
        ("isotope.toml", settings.map(drop))
    } else if has(&["texts"]) {
        (
            "translations",
            texts::TranslationFile::read(bytes).map(drop),
        )
    } else if has(&["moves", "actions"]) {
        (
            "animations",
            animations::AnimationSet::default().change(bytes),
        )
    } else if has(&["transparency", "surface", "scroll"]) {
        let material = material_toml::import(bytes);
        return (
            "materials",
            material
                .map(drop)
                .map_err(|error| (error.line, error.message)),
        );
    } else if has(&["sounds"]) {
        let surface = material_toml::import_surface(bytes);
        return (
            "surfaces",
            surface
                .map(drop)
                .map_err(|error| (error.line, error.message)),
        );
    } else if tables_have(&["usual"]) {
        ("settings", settings::GameSettings::read(bytes).map(drop))
    } else {
        return ("other TOML", Ok(()));
    };
    let checked = result.map_err(|error| (after(&before, error.line), error.message));
    (kind, checked)
}

#[test]
fn settings_and_other_data_can_be_read() {
    let mut report = Report::default();
    for page in pages_with_examples() {
        for block in blocks(&page) {
            let (kind, checked) = match block.kind() {
                Kind::Toml => check_toml(&block.text),
                Kind::Json => {
                    let text = &block.text;
                    let text = match text.starts_with('"') {
                        // Only a part of an object.
                        true => format!("{{{text}}}"),
                        false => text.clone(),
                    };
                    let value = serde_json::from_str::<serde_json::Value>(&text);
                    let value = value.map(drop);
                    (
                        "JSON",
                        value.map_err(|error| (Some(error.line()), error.to_string())),
                    )
                }
                _ => continue,
            };
            report.add(kind, &page, block.line, checked);
        }
    }
    report.finish(&[
        ("menus", 5),
        ("controls", 7),
        ("isotope.toml", 8),
        ("settings", 2),
        ("translations", 1),
        ("animations", 1),
        ("materials", 1),
        ("surfaces", 1),
        ("JSON", 4),
    ]);
}

/// A line without what is between backticks.
fn without_code(line: &str) -> String {
    line.split('`').step_by(2).collect()
}

/// The places in a page that links can go to, as GitHub names them.
fn anchors(text: &Page) -> Vec<String> {
    let mut anchors: Vec<String> = Vec::new();
    let mut counts = BTreeMap::new();
    for (_, line) in prose(text) {
        let ids = line.split("<a id=\"").skip(1);
        anchors.extend(ids.filter_map(|id| Some(id.split_once('"')?.0.into())));
        let title = line.trim_start_matches('#');
        if title.len() == line.len() || !title.starts_with(' ') {
            continue;
        }
        // Of a link, only its text counts.
        let mut title = title.trim().to_lowercase();
        while let Some((before, rest)) = title.split_once("](") {
            let after = rest.split_once(')').map_or("", |(_, after)| after);
            title = format!("{before}{after}");
        }
        let letters = title.chars().filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            _ => c.is_alphanumeric().then_some(c),
        });
        let name: String = letters.collect();
        let count = counts.entry(name.clone()).or_insert(0);
        anchors.push(match count {
            0 => name,
            _ => format!("{name}-{count}"),
        });
        *count += 1;
    }
    anchors
}

fn check_link(page: &Page, link: &str) -> Checked {
    let (file, anchor) = match link.split_once('#') {
        Some((file, anchor)) => (file, Some(anchor)),
        None => (link, None),
    };
    let path = match file {
        "" => page.path.clone(),
        _ => page.path.parent().unwrap().join(file),
    };
    if !path.exists() {
        return Err((None, format!("there is no file for the link {link}")));
    }
    let Some(anchor) = anchor.filter(|_| path.extension().is_some_and(|ending| ending == "md"))
    else {
        return Ok(());
    };
    let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    let (name, path) = (file.into(), path);
    match anchors(&Page { path, name, text })
        .iter()
        .any(|known| known == anchor)
    {
        true => Ok(()),
        false => Err((None, format!("there is no heading for the link {link}"))),
    }
}

#[test]
fn links_go_to_what_exists() {
    let mut report = Report::default();
    for page in pages() {
        for (i, line) in prose(&page) {
            let line = without_code(line);
            let links = line.split("](").skip(1);
            for link in links.filter_map(|link| Some(link.split_once(')')?.0)) {
                if !link.contains("://") && !link.starts_with("mailto:") {
                    report.add("links", &page, i, check_link(&page, link));
                }
            }
        }
    }
    report.finish(&[("links", 500)]);
}
