// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::sync::Arc;

use assets::{Name, Source};
use project::{Error, Project, ShortName};

use crate::{ORIGINAL, ORIGINAL_NAME, Translation, TranslationFile};

pub const FOLDER: &str = "texts";
/// Files in the folder.
const MAX_LANGUAGES: usize = 64;

/// A game in all of its languages. The default has only the one that it is written in.
#[derive(Clone, Debug)]
pub struct Texts {
    languages: Vec<Language>,
    usual: usize,
}

#[derive(Clone, Debug)]
struct Language {
    code: String,
    name: String,
    translation: Arc<Translation>,
}

impl Default for Texts {
    fn default() -> Self {
        Self::written_in(None)
    }
}

impl Texts {
    fn written_in(language: Option<&ShortName>) -> Self {
        let (code, name) = match language {
            Some(language) => (&**language, &**language),
            None => (ORIGINAL, ORIGINAL_NAME),
        };
        Self {
            languages: vec![Language {
                code: code.into(),
                name: name.into(),
                translation: Arc::default(),
            }],
            usual: 0,
        }
    }

    /// Such as `de` and `Deutsch`. The first is the one that the game is written in, and
    /// the others are in the order of the first part.
    pub fn languages(&self) -> impl Iterator<Item = (&str, &str)> {
        let languages = self.languages.iter();
        languages.map(|language| (&*language.code, &*language.name))
    }

    /// The language for someone who has chosen none.
    pub fn usual(&self) -> &str {
        &self.languages[self.usual].code
    }

    /// Leaves all texts as they are if there is no such language.
    pub fn translation(&self, language: &str) -> Arc<Translation> {
        let place = self.place(language);
        place.map_or_else(Arc::default, |place| {
            self.languages[place].translation.clone()
        })
    }

    fn place(&self, language: &str) -> Option<usize> {
        let mut languages = self.languages.iter();
        languages.position(|other| other.code == language)
    }

    fn add(&mut self, code: &str, file: TranslationFile) {
        let language = Language {
            code: code.into(),
            name: file.name.to_string(),
            translation: file.translation.into(),
        };
        match self.place(code) {
            Some(place) => self.languages[place] = language,
            None => self.languages.push(language),
        }
    }
}

/// The languages of a project. `system` is the one of the computer, such as `pt-br`: it is
/// the usual one if the game has it, or else `pt`. A file with a mistake is left out,
/// which the errors and the log explain.
pub fn load(project: Option<&Project>, system: Option<&str>) -> (Texts, Vec<Error>) {
    let Some(project) = project else {
        return Default::default();
    };
    let mut texts = Texts::written_in(project.settings.language.as_ref());
    let mut errors = Vec::new();
    let mistake = |file: &str, message: String| Error {
        file: file.into(),
        line: None,
        message,
        fix: None,
    };
    let names = project.names_in(FOLDER, MAX_LANGUAGES);
    let names = names.unwrap_or_else(|why| {
        errors.push(mistake(FOLDER, why));
        Vec::new()
    });
    for file in names.iter().filter(|file| file.ends_with(".toml")) {
        let (_, code) = file.rsplit_once('/').unwrap_or_default();
        let Some(code) = code.strip_suffix(".toml").and_then(ShortName::new) else {
            let expected = ShortName::EXPECTED;
            let message = format!("no language has this name, because it needs {expected}");
            errors.push(mistake(file, message));
            continue;
        };
        let bytes = Name::new(file);
        let bytes = bytes.and_then(|name| project.files().read(&name, TranslationFile::MAX_BYTES));
        match bytes.map_err(|error| mistake(file, error.to_string())) {
            Ok(bytes) => match TranslationFile::read(&bytes) {
                Ok(read) => texts.add(&code, read),
                Err(error) => errors.push(Error {
                    file: file.clone(),
                    ..error
                }),
            },
            Err(error) => errors.push(error),
        }
    }
    if let Some(system) = system {
        let wide = system.split('-').next().unwrap_or_default();
        let place = texts.place(system).or_else(|| texts.place(wide));
        texts.usual = place.unwrap_or_default();
    }
    for Error {
        file,
        line,
        message,
        ..
    } in &errors
    {
        tracing::warn!(file, line, error = message, "left out a translation");
    }
    (texts, errors)
}
