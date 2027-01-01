// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The texts of a project that players read, and which of them have translations.

use crate::names::MAX_FILES;
use assets::{Name, Source};
use commands::{Command, Context, Error};
use controls::Controls;
use menus::Needed;
use project::{
    FontFile, MAX_SETTINGS_BYTES, Project, ProjectSettings, SettingsFile, Warning, Workspace,
};
use schemars::JsonSchema;
use script_api::MAX_SOURCE_BYTES;
use serde::{Deserialize, Serialize};
use settings::{GameSettings, Setting, Settings, name};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use texts::{Texts, TranslationFile};
use ui::Font;
use world::ScreenPlace;

/// So that an answer stays readable.
const MAX_SHOWN: usize = 1000;
const MAX_PROBLEMS: usize = 100;
/// Characters without a font that `check-project` names for one file.
const MAX_LETTERS: usize = 5;
/// Functions of scripts that show a text.
const SHOW: [&str; 6] = [
    "show_text(",
    "show_message(",
    "draw_text(",
    "add_text(",
    "add_part(",
    "translate(",
];

pub fn commands() -> [Command; 1] {
    [Command::read_only(
        "list-texts",
        "Lists the texts of a project that players read, with their translations: those of \
         menus, controls, settings and scripts, and what the engine itself says. Finds only \
         texts that scripts have between quotes.",
        list_texts,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ListTexts {
    /// Name of the project's folder.
    folder: String,
    /// Shows only this language, such as de, even if there is no file for it yet.
    /// All unless given.
    #[serde(default)]
    language: Option<String>,
    /// Lists only what has no translation in one of the languages shown.
    #[serde(default)]
    missing: bool,
    /// How many to leave out at the start, to see more than the first 1000.
    #[serde(default)]
    skip: usize,
}

#[derive(Serialize, JsonSchema)]
struct TextList {
    /// The language that the game is written in, or original if isotope.toml
    /// doesn't say which it is.
    written_in: String,
    /// Those that it is translated to.
    languages: Vec<Language>,
    /// At most 1000. Each is there once, where it was found first.
    texts: Vec<Listed>,
    /// How many there are, with those that are not shown.
    count: usize,
    /// Files with mistakes. Their texts are missing here. At most 100.
    mistakes: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct Language {
    /// The name of its file, without the folder and the ending.
    language: String,
    /// What players choose, or nothing if there is no file yet.
    name: Option<String>,
    /// How many texts have no translation.
    missing: usize,
}

#[derive(Serialize, JsonSchema)]
struct Listed {
    /// As it is written, which is what belongs on the left side.
    text: String,
    /// The file with it, or nothing if it is the engine's own.
    file: Option<String>,
    /// The line there, if it is known.
    line: Option<usize>,
    /// What players read instead, by language.
    translations: BTreeMap<String, String>,
}

/// A text that players read.
struct Found {
    text: String,
    file: Option<String>,
    line: Option<usize>,
}

/// Each only once.
#[derive(Default)]
struct List {
    found: Vec<Found>,
    known: HashSet<String>,
    mistakes: Vec<project::Error>,
}

impl List {
    fn add(&mut self, text: &str, file: Option<&str>, line: Option<usize>) {
        // Nobody translates `...` or `100 %`.
        if text.contains(char::is_alphabetic) && self.known.insert(text.into()) {
            self.found.push(Found {
                text: text.into(),
                file: file.map(String::from),
                line,
            });
        }
    }

    /// What every player sees without a script.
    fn of_screens(project: &Project) -> Self {
        let mut list = Self::default();
        let (menus, mistakes) = menus::load(Some(project));
        list.mistakes.extend(mistakes);
        let mut actions = BTreeSet::new();
        for (name, menu) in &menus {
            let file = format!("menus/{name}.toml");
            for (line, text) in menu.texts() {
                list.add(text, Some(&file), Some(line));
            }
            let needs = menu.needs().into_iter();
            actions.extend(needs.filter_map(|(_, needed)| match needed {
                Needed::Action(name) => Some(name),
                _ => None,
            }));
        }
        list.of_controls(project, &actions);
        list.of_settings(project);
        list
    }

    fn of_controls(&mut self, project: &Project, in_menus: &BTreeSet<&str>) {
        let files = project.names_in("controls", MAX_FILES).unwrap_or_default();
        for file in files.iter().filter(|file| file.ends_with(".toml")) {
            let bytes = Name::new(file);
            let bytes = bytes.and_then(|name| project.files().read(&name, MAX_SETTINGS_BYTES));
            // `check-project` reports the others.
            let Some(Ok(controls)) = bytes.ok().map(|bytes| Controls::read(&bytes)) else {
                continue;
            };
            for (name, action) in controls.actions() {
                if action.label != **name {
                    self.add(&action.label, Some(file), None);
                }
            }
        }
        let mut choices = project.settings.all_play();
        if choices.any(|play| play.controls.is_none()) {
            for (name, action) in Controls::default().actions() {
                if in_menus.contains(&**name) {
                    self.add(&action.label, None, None);
                }
            }
        }
    }

    fn of_settings(&mut self, project: &Project) {
        let settings = match GameSettings::of(project) {
            Ok(settings) => Settings::new(settings),
            Err(error) => return self.mistakes.push(error),
        };
        let file = Some("settings.toml");
        for listed in settings.list() {
            if listed.label != listed.name {
                self.add(listed.label, file, None);
            }
            // The engine names those of these two.
            if let Setting::Choice { choices, .. } = &listed.setting
                && ![name::LANGUAGE, name::RENDERER].contains(&listed.name)
            {
                for (_, label) in choices {
                    self.add(label, file, None);
                }
            }
        }
    }

    fn of_scripts(&mut self, project: &Project) {
        let (scripts, mistakes) = project.read_scripts(MAX_SOURCE_BYTES);
        let (view_scripts, more) = project.read_view_scripts(MAX_SOURCE_BYTES);
        self.mistakes.extend(mistakes.into_iter().chain(more));
        for (file, source) in scripts.iter().chain(&view_scripts) {
            for (line, text) in shown_by(source) {
                self.add(&text, Some(file), Some(line));
            }
        }
    }
}

/// The texts between quotes that a script gives to the functions that show one, with
/// their lines. This doesn't know the language of the script, so it only guesses.
fn shown_by(source: &str) -> Vec<(usize, String)> {
    let mut texts = Vec::new();
    for function in SHOW {
        for (at, _) in source.match_indices(function) {
            let start = at + function.len();
            for (place, text) in arguments(&source[start..]) {
                let is_place = ScreenPlace::ALL.iter().any(|place| place.name() == text);
                if !is_place && text != "middle" {
                    let before = &source[..start + place];
                    texts.push((1 + before.matches('\n').count(), text));
                }
            }
        }
    }
    texts.sort();
    texts
}

/// What is between quotes in a call, but not in another call inside of it, and where it
/// starts.
fn arguments(source: &str) -> Vec<(usize, String)> {
    let mut texts = Vec::new();
    let mut depth = 0;
    let mut letters = source.char_indices();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '(' => depth += 1,
            ')' if depth == 0 => break,
            ')' => depth -= 1,
            '"' | '\'' | '`' => {
                let mut text = String::new();
                while let Some((_, next)) = letters.next().filter(|(_, next)| *next != letter) {
                    match next {
                        '\\' => match letters.next() {
                            Some((_, 'n')) => text.push('\n'),
                            other => text.extend(other.map(|(_, letter)| letter)),
                        },
                        _ => text.push(next),
                    }
                }
                // The script fills in the braces between these.
                let is_ready = letter == '`' && text.contains('{');
                if depth == 0 && !is_ready {
                    texts.push((at, text));
                }
            }
            _ => {}
        }
    }
    texts
}

/// What `check-project` warns about: mistakes in the files, and how much is missing.
pub fn check(project: &Project) -> Vec<project::Error> {
    let (texts, mut mistakes) = texts::load(Some(project), None);
    let (written, translated) = split(&texts);
    let warning = |file: &str, message: String, fix: String| project::Error {
        file: file.into(),
        line: None,
        message,
        fix: Some(fix),
    };
    mistakes.extend(without_letters(project));
    if translated.is_empty() {
        return mistakes;
    }
    match &project.settings.language {
        None => mistakes.push(warning(
            ProjectSettings::FILE,
            "doesn't say which language the game is written in, so players read \"Original\""
                .into(),
            "add it, such as language = \"en\"".into(),
        )),
        Some(_) if written.0 == written.1 => {
            let file = format!("{}/{}.toml", texts::FOLDER, written.0);
            mistakes.push(warning(
                ProjectSettings::FILE,
                format!(
                    "without {file}, players read {:?} as the language",
                    written.0
                ),
                format!("add {file} with the name, such as name = \"English\""),
            ));
        }
        Some(_) => {}
    }
    let found = List::of_screens(project).found;
    for (language, _) in translated {
        let translation = texts.translation(language);
        let mut missing = found.iter();
        let mut missing = missing
            .by_ref()
            .filter(|found| translation.get(&found.text).is_none());
        if let Some(first) = missing.next() {
            let example: String = first.text.chars().take(60).collect();
            let message = format!(
                "{} of {} texts of menus, controls and settings have no translation, such as \
                 {example:?}",
                1 + missing.count(),
                found.len()
            );
            let fix = format!("list-texts with --language {language} --missing shows them");
            let file = format!("{}/{language}.toml", texts::FOLDER);
            mistakes.push(warning(&file, message, fix));
        }
    }
    mistakes
}

/// Warnings about the characters in the texts of menus, translations and scripts that
/// players would see as empty boxes, because no font of the game has them: at most
/// [`MAX_LETTERS`] for a file, each with the first line that has the character.
fn without_letters(project: &Project) -> Vec<project::Error> {
    // A broken font is left out, as in the game. Its own check reports it.
    let list = |folder: &Name, max| project.files().list(folder, max);
    let fonts = FontFile::all(list).unwrap_or_default().into_iter();
    let fonts = fonts.filter_map(|font| {
        let file = (project.files()).read(&font.file, <Font as assets::Asset>::MAX_FILE_BYTES);
        ui::import(&file.ok()?).ok().map(Arc::new)
    });
    let fonts: Vec<Arc<Font>> = fonts.collect();

    let mut warnings = Vec::new();
    let mut check = |file: &str, texts: &mut dyn Iterator<Item = (usize, &str)>| {
        warnings.extend(letters_missing_in(file, texts, &fonts));
    };
    let (menus, _) = menus::load(Some(project));
    for (name, menu) in &menus {
        let file = format!("menus/{name}.toml");
        check(&file, &mut menu.texts().into_iter());
    }
    let files = project.names_in(texts::FOLDER, MAX_FILES);
    for file in files
        .iter()
        .flatten()
        .filter(|file| file.ends_with(".toml"))
    {
        let name = Name::new(file);
        let bytes = name.and_then(|name| project.files().read(&name, TranslationFile::MAX_BYTES));
        let Ok(text) = bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()) else {
            continue;
        };
        // Also what a comment says would be no harm, but nobody reads it in the game.
        let lines = (1..).zip(text.lines());
        let mut lines = lines.filter(|(_, line)| !line.trim_start().starts_with('#'));
        check(file, &mut lines);
    }
    let (scripts, _) = project.read_scripts(MAX_SOURCE_BYTES);
    let (view_scripts, _) = project.read_view_scripts(MAX_SOURCE_BYTES);
    for (file, source) in scripts.iter().chain(&view_scripts) {
        let shown = shown_by(source);
        let mut shown = shown.iter().map(|(line, text)| (*line, &**text));
        check(file, &mut shown);
    }
    warnings
}

/// The warnings for one file, whose texts come with their lines.
fn letters_missing_in(
    file: &str,
    texts: &mut dyn Iterator<Item = (usize, &str)>,
    fonts: &[Arc<Font>],
) -> Vec<project::Error> {
    // Each character with the first line that has it.
    let mut found: Vec<(char, usize)> = Vec::new();
    for (line, text) in texts {
        for letter in ui::missing_letters(text, fonts) {
            match found.iter_mut().find(|(other, _)| *other == letter) {
                Some((_, first)) => *first = (*first).min(line),
                None => found.push((letter, line)),
            }
        }
    }
    found.sort_by_key(|(letter, line)| (*line, *letter));
    let more = found.len().saturating_sub(MAX_LETTERS);
    let warnings = found.iter().take(MAX_LETTERS).enumerate();
    let warnings = warnings.map(|(place, (letter, line))| {
        let code = u32::from(*letter);
        let mut message = format!(
            "players see an empty box instead of \"{letter}\" (U+{code:04X}), because no font \
             of the game has this character"
        );
        if more > 0 && place + 1 == MAX_LETTERS {
            message += &format!(", and {more} more characters of this file");
        }
        project::Error {
            file: file.into(),
            line: Some(*line),
            message,
            fix: Some(
                "use another character, or add a font that has it: fonts/interface.ttf is for \
                 all texts"
                    .into(),
            ),
        }
    });
    warnings.collect()
}

type Named<'a> = (&'a str, &'a str);

/// The language that the game is written in, and the others.
fn split(texts: &Texts) -> (Named<'_>, Vec<Named<'_>>) {
    let mut languages = texts.languages();
    let written = languages.next().unwrap_or_default();
    (written, languages.collect())
}

fn list_texts(context: &Context, input: ListTexts) -> Result<TextList, Error> {
    let folder = &input.folder;
    let project = context.get::<Workspace>()?.open(folder)?;
    let (texts, mistakes) = texts::load(Some(&project), None);
    let mut list = List::of_screens(&project);
    list.of_scripts(&project);
    for text in game_start::own_texts() {
        list.add(&text, None, None);
    }
    list.mistakes.extend(mistakes);

    let (written, translated) = split(&texts);
    let shown: Vec<(&str, Option<&str>)> = match &input.language {
        None => translated
            .iter()
            .map(|(code, name)| (*code, Some(*name)))
            .collect(),
        Some(wanted) => {
            let mut languages = texts.languages();
            let found = languages.find(|(code, _)| code == wanted);
            vec![(wanted, found.map(|(_, name)| name))]
        }
    };
    let translations: Vec<_> = shown
        .iter()
        .map(|(code, _)| (*code, texts.translation(code)))
        .collect();
    let languages = shown.iter().zip(&translations);
    let languages = languages.map(|((language, name), (_, translation))| Language {
        language: language.to_string(),
        name: name.map(String::from),
        missing: (list.found.iter())
            .filter(|found| translation.get(&found.text).is_none())
            .count(),
    });
    let languages = languages.collect();
    let found = list.found.into_iter().map(|Found { text, file, line }| {
        let all = translations.iter();
        let all = all.filter_map(|(code, translation)| {
            Some((code.to_string(), translation.get(&text)?.to_string()))
        });
        Listed {
            translations: all.collect(),
            text,
            file,
            line,
        }
    });
    let is_wanted =
        |listed: &Listed| !input.missing || listed.translations.len() < translations.len();
    let found: Vec<_> = found.filter(is_wanted).collect();
    let mistakes = list.mistakes.into_iter().take(MAX_PROBLEMS);
    Ok(TextList {
        written_in: written.0.into(),
        languages,
        count: found.len(),
        texts: found.into_iter().skip(input.skip).take(MAX_SHOWN).collect(),
        mistakes: mistakes.map(|error| error.inside(folder).into()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::shown_by;

    #[test]
    fn it_finds_what_scripts_show() {
        let source = "show_text('top left', 'Open the\\ndoor', who('x'))
            log('no')
            draw_text(\"middle\",
                \"It's {count}\", 5) show_text('top', `{count}`)
            translate(`plain`) show_text('open";
        let found = shown_by(source);
        let texts: Vec<_> = found.iter().map(|(line, text)| (*line, &**text)).collect();
        assert_eq!(
            texts,
            [
                (1, "Open the\ndoor"),
                (4, "It's {count}"),
                (5, "open"),
                (5, "plain")
            ]
        );
    }
}
