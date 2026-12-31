// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs;
use std::path::PathBuf;

use texts::{Text, TranslationFile, load};

fn german(file: &str) -> impl Fn(&str) -> String {
    let file = format!("name = 'Deutsch'\n[texts]\n{file}");
    let read = TranslationFile::read(file.as_bytes()).unwrap();
    move |text| read.translation.translate(text).into()
}

#[test]
fn changing_parts_can_have_another_order() {
    let german = german(
        "'{count} minutes ago' = 'vor {count} Minuten'
        '{who} found {what}: {why}' = '{what} von {who} gefunden'
        'nobody' = 'niemandem'",
    );
    let ago = Text::new("{count} minutes ago").with("count", 5);
    assert_eq!(ago.translated(&german), "vor 5 Minuten");
    assert_eq!(ago.to_string(), "5 minutes ago");
    // A name stays, even one that looks like something else.
    let found = Text::new("{who} found {what}: {why}")
        .with_text("who", "nobody")
        .with("what", "nobody {who} } {")
        .with("why", "");
    assert_eq!(
        found.translated(&german),
        "nobody {who} } { von niemandem gefunden"
    );
    assert_eq!(found.to_string(), "nobody found nobody {who} } {: ");
    for text in ["{", "}", "{}", "a{b", "{A}", "{a b}", "{{a}}", "{left}", ""] {
        assert_eq!(Text::from(text).translated(&german), text);
    }
}

#[test]
fn a_mistake_has_a_line_and_says_what_to_write() {
    for (file, line, wanted) in [
        ("[texts]\n", None, "missing field `name`"),
        ("name = 'a'\ntext = 1", Some(2), "unknown field"),
        ("name = 'a'\n[texts]\n'a' = ''", Some(3), "1 to 2000"),
        ("name = 'a'\n[texts]\n'a' = \"\\t\"", Some(3), "control"),
        ("name = 'a'\n[texts]\n'a' = 1", Some(3), "1 to 2000"),
        ("name = 'a'\n[texts]\na = 'b'\na = 'c'", Some(4), "a"),
        (
            "name = 'a'\n[texts]\n\n'{a} b' = '{a} {b}'",
            Some(4),
            "has no {b}",
        ),
    ] {
        let error = TranslationFile::read(file.as_bytes()).unwrap_err();
        let has_line = line.is_none() || error.line == line;
        assert!(has_line && error.message.contains(wanted), "{error:?}");
    }
    let large = "#".repeat(TranslationFile::MAX_BYTES + 1);
    assert!(TranslationFile::read(large.as_bytes()).is_err());
}

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn project(name: &str, language: &str, files: &[(&str, &str)]) -> (Temp, project::Project) {
    let parent = format!("isotope-texts-{name}-{}", std::process::id());
    let temp = Temp(std::env::temp_dir().join(parent));
    fs::create_dir(&temp.0).unwrap();
    let line = |text| project::Line::new(text).unwrap();
    let new = project::NewProject {
        folder: project::FolderName::new("game").unwrap(),
        name: line("Game"),
        author: line("Ada"),
        license: line("MIT"),
    };
    project::create(&temp.0, &new).unwrap();
    let folder = temp.0.join("game");
    let settings = fs::read_to_string(folder.join("isotope.toml")).unwrap();
    fs::write(
        folder.join("isotope.toml"),
        format!("{language}\n{settings}"),
    )
    .unwrap();
    fs::create_dir_all(folder.join("texts")).unwrap();
    for (name, file) in files {
        fs::write(folder.join("texts").join(name), file).unwrap();
    }
    let project = project::open(&folder, &["net_memory"]).unwrap();
    (temp, project)
}

#[test]
fn the_language_of_the_system_counts_if_the_game_has_it() {
    let files = [
        ("de.toml", "name = 'Deutsch'"),
        ("pt.toml", "name = 'Português'"),
        ("pt-br.toml", "name = 'Português (Brasil)'"),
        ("fr.toml", "nom = 'Français'"),
        ("French.toml", "name = 'Français'"),
    ];
    let (_temp, project) = project("system", "language = 'en'", &files);
    for (system, usual) in [
        (None, "en"),
        (Some("de-at"), "de"),
        (Some("pt-br"), "pt-br"),
        (Some("pt-pt"), "pt"),
        (Some("fr-fr"), "en"),
        (Some("en-gb"), "en"),
        (Some("ja"), "en"),
    ] {
        assert_eq!(load(Some(&project), system).0.usual(), usual, "{system:?}");
    }
    let (texts, errors) = load(Some(&project), None);
    let languages: Vec<_> = texts.languages().map(|(code, _)| code).collect();
    assert_eq!(languages, ["en", "de", "pt-br", "pt"]);
    let mut files: Vec<_> = errors.iter().map(|error| &*error.file).collect();
    files.sort();
    assert_eq!(files, ["texts/French.toml", "texts/fr.toml"]);
}

#[test]
fn a_game_need_not_name_its_language() {
    let (_temp, first) = project("unnamed", "", &[("de.toml", "name = 'Deutsch'")]);
    let (texts, _) = load(Some(&first), None);
    let languages: Vec<_> = texts.languages().collect();
    assert_eq!(languages, [("original", "Original"), ("de", "Deutsch")]);
    // Its own file says how the language is called, and can change texts too.
    let english = ("en.toml", "name = 'English'\n[texts]\na = 'b'");
    let (_temp, named) = project("named", "language = 'en'", &[english]);
    let (texts, _) = load(Some(&named), None);
    assert_eq!(texts.languages().collect::<Vec<_>>(), [("en", "English")]);
    assert_eq!(texts.translation("en").translate("a"), "b");
    assert_eq!(texts.translation("de").translate("a"), "a");
}
