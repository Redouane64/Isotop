// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which rows the panel Files has: folders with friendly names, and the files in those that
//! are open.

use crate::kind::{KINDS, Kind, SETTINGS};
use editor_api::egui::Color32;
use editor_api::{Icon, MapScript, TextFile};
use project::split_package;
use std::collections::{BTreeMap, HashMap, HashSet};

pub const PROJECT: &str = "isotope.toml";
pub const PACKAGES: &str = "packages";
const FOLDER: Color32 = Color32::from_rgb(222, 184, 108);
const PLAIN: Color32 = Color32::from_rgb(170, 180, 190);

pub struct Row<'a> {
    /// No other row has the same: the path of the file or folder.
    pub id: String,
    pub depth: usize,
    pub icon: Icon,
    pub color: Color32,
    pub name: &'a str,
    /// At the right.
    pub note: String,
    pub hint: String,
    pub what: What<'a>,
}

impl Row<'_> {
    fn is_open(&self) -> bool {
        matches!(self.what, What::Folder { is_open: true, .. })
    }
}

pub enum What<'a> {
    Folder {
        is_open: bool,
        /// Which of `KINDS` new files in it have. None in packages.
        kind: Option<usize>,
    },
    File(&'a TextFile),
}

/// What people chose to see.
pub struct Wanted<'a> {
    /// Of the search, in small letters. Every name must have all of them.
    pub words: &'a [String],
    /// All files, if there is none.
    pub only: Option<HashSet<&'a str>>,
    /// Whether a folder is open, by its path.
    pub is_open: &'a dyn Fn(&str) -> bool,
    pub scripts: &'a Scripts<'a>,
}

/// By package and file: what the type of a script is, and how many entities have it.
pub struct Scripts<'a>(HashMap<(Option<&'a str>, &'a str), (&'a str, usize)>);

impl<'a> Scripts<'a> {
    pub fn new(scripts: &[MapScript<'a>]) -> Self {
        let scripts = scripts.iter().map(|script| {
            let about = script.entity_type.description();
            (split_package(script.file), (about, script.entities.len()))
        });
        Self(scripts.collect())
    }
}

pub fn file_name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or_default()
}

/// Which of `KINDS` a file has. None for `isotope.toml`.
fn kind_of(file: &str) -> Option<usize> {
    let folder = match file.split_once('/') {
        Some((folder, _)) => folder,
        None if file == SETTINGS => "",
        None => return None,
    };
    KINDS.iter().position(|kind| kind.folder == folder)
}

/// The paths of the folders that a file is in.
pub fn folders_of(file: &TextFile) -> Vec<String> {
    match (&file.package, file.name.split_once('/')) {
        (Some(package), _) => vec![PACKAGES.into(), format!("{PACKAGES}/{package}")],
        (None, Some((folder, _))) => vec![folder.into()],
        (None, None) => Vec::new(),
    }
}

/// `files` are sorted by name.
pub fn rows<'a>(files: &'a [TextFile], wanted: &Wanted) -> Vec<Row<'a>> {
    let mut own: [Vec<&TextFile>; KINDS.len()] = Default::default();
    let mut packages: BTreeMap<&str, Vec<&TextFile>> = BTreeMap::new();
    let mut project = None;
    for file in files.iter().filter(|file| is_wanted(file, wanted)) {
        match (&file.package, kind_of(&file.name)) {
            (Some(package), _) => packages.entry(package).or_default().push(file),
            (None, Some(kind)) => own[kind].push(file),
            (None, None) => project = Some(file),
        }
    }
    let mut rows = Vec::new();
    for (i, (kind, files)) in KINDS.iter().zip(own).enumerate() {
        if !kind.needs_name() {
            rows.extend(project.map(|project| file_row(project, 0, wanted)));
            rows.extend(files.into_iter().map(|file| file_row(file, 0, wanted)));
            continue;
        }
        if files.is_empty() {
            continue;
        }
        let title = Row {
            note: files.len().to_string(),
            hint: format!("{}/\nA right click makes a new file in it.", kind.folder),
            ..folder(kind.folder, 0, kind.title, Some(i), wanted)
        };
        let is_open = title.is_open();
        rows.push(title);
        if is_open {
            rows.extend(files.into_iter().map(|file| file_row(file, 1, wanted)));
        }
    }
    if packages.is_empty() {
        return rows;
    }
    let title = Row {
        note: "read only".into(),
        hint: "Files that came with packages. You can read them, but not change them.".into(),
        ..folder(PACKAGES, 0, "Packages", None, wanted)
    };
    let is_open = title.is_open();
    rows.push(title);
    if !is_open {
        return rows;
    }
    for (package, mut files) in packages {
        let title = Row {
            icon: Icon::Package,
            note: files.len().to_string(),
            hint: format!("The package {package}"),
            ..folder(&format!("{PACKAGES}/{package}"), 1, package, None, wanted)
        };
        let is_open = title.is_open();
        rows.push(title);
        if is_open {
            files.sort_by_key(|file| kind_of(&file.name));
            rows.extend(files.into_iter().map(|file| file_row(file, 2, wanted)));
        }
    }
    rows
}

fn is_wanted(file: &TextFile, wanted: &Wanted) -> bool {
    let is_needed = |only: &HashSet<&str>| only.contains(&*file.name);
    if !wanted.only.as_ref().is_none_or(is_needed) {
        return false;
    }
    let name = format!("{} {}", file_name(&file.name), title(&file.name)).to_lowercase();
    wanted.words.iter().all(|word| name.contains(word))
}

/// What the row of a file says.
fn title(file: &str) -> &str {
    match (file, kind_of(file).map(|kind| &KINDS[kind])) {
        (PROJECT, _) => "Project settings",
        (SETTINGS, Some(kind)) => kind.title,
        _ => file_name(file),
    }
}

fn folder<'a>(
    id: &str,
    depth: usize,
    name: &'a str,
    kind: Option<usize>,
    wanted: &Wanted,
) -> Row<'a> {
    let is_open = (wanted.is_open)(id);
    Row {
        id: id.into(),
        depth,
        icon: if is_open {
            Icon::FolderOpen
        } else {
            Icon::Folder
        },
        color: FOLDER,
        name,
        note: String::new(),
        hint: String::new(),
        what: What::Folder { is_open, kind },
    }
}

fn file_row<'a>(file: &'a TextFile, depth: usize, wanted: &Wanted) -> Row<'a> {
    let kind: Option<&Kind> = kind_of(&file.name).map(|kind| &KINDS[kind]);
    let about = kind.map_or("The name, the maps and the limits of the game", |k| k.about);
    let mut hint = format!("{}\n{about}", file.name);
    if let Some(package) = &file.package {
        hint += &format!("\nFrom the package {package}, so it can't be changed");
    }
    let mut note = String::new();
    let key = (file.package.as_deref(), &*file.name);
    if let Some((about, count)) = wanted.scripts.0.get(&key) {
        note = match count {
            1 => "1 entity".into(),
            _ => format!("{count} entities"),
        };
        hint += &format!("\n\n{about}\nUsed by {note} of this map");
    }
    let name = title(&file.name);
    if name != file_name(&file.name) {
        note = file.name.clone();
    }
    Row {
        id: file.name.clone(),
        depth,
        icon: kind.map_or(Icon::Settings, |kind| kind.icon),
        color: kind.map_or(PLAIN, |kind| kind.color),
        name,
        note,
        hint,
        what: What::File(file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, package: Option<&str>) -> TextFile {
        TextFile {
            name: name.into(),
            package: package.map(String::from),
        }
    }

    fn names(files: &[TextFile], search: &str, only: Option<&[&str]>, open: &[&str]) -> String {
        let words: Vec<_> = search.split_whitespace().map(String::from).collect();
        let wanted = Wanted {
            words: &words,
            only: only.map(|only| only.iter().copied().collect()),
            is_open: &|id| open.contains(&id) || open == ["*"],
            scripts: &Scripts(HashMap::from([
                ((None, "scripts/a.x"), ("An a", 2)),
                ((Some("p"), "scripts/a.x"), ("Another", 1)),
            ])),
        };
        let rows = rows(files, &wanted);
        let rows = rows.iter().map(|row| {
            let note = match row.note.as_str() {
                "" => String::new(),
                note => format!(" [{note}]"),
            };
            format!("{}{}{note}", "  ".repeat(row.depth), row.name)
        });
        rows.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn folders_have_an_order_and_empty_ones_are_hidden() {
        let files = [
            file("isotope.toml", None),
            file("materials/b.toml", None),
            file("materials/c.toml", Some("p")),
            file("menus/a.toml", None),
            file("scripts/a.x", None),
            file("scripts/b.x", Some("p")),
            file("settings.toml", None),
        ];
        let all = "Scripts [1]\n  a.x [2 entities]\nMenus [1]\nMaterials [1]\n\
                   Project settings [isotope.toml]\nPlayer settings [settings.toml]\n\
                   Packages [read only]";
        assert_eq!(names(&files, "", None, &["scripts"]), all);
        let packages = ["packages", "packages/p"];
        let used = ["scripts/b.x", "materials/c.toml"];
        let some = "Packages [read only]\n  p [2]\n    b.x\n    c.toml";
        assert_eq!(names(&files, "", Some(&used), &packages), some);
        let found = "Menus [1]\n  a.toml";
        assert_eq!(
            names(&files, "a toml", Some(&["menus/a.toml"]), &["*"]),
            found
        );
        assert_eq!(
            names(&files, "project", None, &[]),
            "Project settings [isotope.toml]"
        );
        assert_eq!(names(&files, "nothing", None, &["*"]), "");
    }

    #[test]
    fn a_script_of_a_package_counts_its_own_entities() {
        let files = [file("scripts/a.x", Some("p"))];
        let all = "Packages [read only]\n  p [1]\n    a.x [1 entity]";
        assert_eq!(names(&files, "", None, &["*"]), all);
        for folder in folders_of(&files[0]) {
            assert!(["packages", "packages/p"].contains(&&*folder));
        }
    }
}
