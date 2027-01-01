// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Decides which project the agent works on.

use crate::agents::announce::Announcement;
use project::{ProjectSettings, SettingsFile};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_NEARBY: usize = 100;
/// How many folders [`nearby`] looks at, so that it is quick in a home folder too.
const MAX_LOOKED_AT: usize = 2000;

/// All paths are as [`std::fs::canonicalize`] says them.
pub struct Situation<'a> {
    /// Where the agent runs.
    pub started_in: &'a Path,
    /// The project that `choose-project` was called with.
    pub chosen: Option<&'a Path>,
    /// The one that the agent worked on last.
    pub last: Option<&'a Path>,
    pub open: &'a [Announcement],
    /// From [`nearby`].
    pub nearby: &'a [PathBuf],
}

#[derive(Clone, PartialEq)]
pub enum Target {
    /// In this window of the editor, which has an address.
    Window(Announcement),
    /// Without a window.
    Alone(PathBuf),
}

#[derive(Debug, PartialEq)]
pub enum Unclear {
    /// It is open in a window that lets no agents in.
    Closed(PathBuf),
    /// The agent has to choose one of them.
    Several(Vec<PathBuf>),
    /// There is no project.
    Nothing,
}

pub fn choose(situation: &Situation) -> Result<Target, Unclear> {
    let Situation {
        started_in,
        chosen,
        last,
        open,
        nearby,
    } = *situation;
    let around = nearby.iter().filter(|p| started_in.starts_with(p));
    let around = around.max_by_key(|project| project.components().count());
    if let Some(wanted) = chosen.or(around.map(PathBuf::as_path)) {
        return in_project(wanted, open);
    }

    let with_address = open.iter().filter(|window| window.address.is_some());
    let mut projects: Vec<&Path> = with_address.map(|window| &*window.project).collect();
    if projects.iter().any(|p| p.starts_with(started_in)) {
        projects.retain(|p| p.starts_with(started_in));
    }
    projects.sort();
    projects.dedup();
    match (&projects[..], last, nearby) {
        ([only], _, _) => in_project(only, open),
        ([_, ..], Some(last), _) if projects.contains(&last) => in_project(last, open),
        ([], Some(last), _) => in_project(last, open),
        ([], None, [only]) => in_project(only, open),
        ([], None, []) => match open.first() {
            Some(window) => Err(Unclear::Closed(window.project.clone())),
            None => Err(Unclear::Nothing),
        },
        _ => {
            let mut others: Vec<&Path> = nearby.iter().map(PathBuf::as_path).collect();
            others.retain(|project| !projects.contains(project));
            others.sort();
            others.dedup();
            let all = projects.into_iter().chain(others);
            Err(Unclear::Several(all.map(Path::to_path_buf).collect()))
        }
    }
}

fn in_project(project: &Path, open: &[Announcement]) -> Result<Target, Unclear> {
    let mut windows = open.iter().filter(|window| window.project == project);
    if let Some(window) = windows.clone().find(|window| window.address.is_some()) {
        return Ok(Target::Window(window.clone()));
    }
    match windows.next() {
        Some(_) => Err(Unclear::Closed(project.into())),
        None => Ok(Target::Alone(project.into())),
    }
}

/// The project that `folder` is in, or else those in it, at most two levels down. Does not
/// look for more inside a project.
pub fn nearby(folder: &Path) -> Vec<PathBuf> {
    let Ok(folder) = folder.canonicalize() else {
        return Vec::new();
    };
    if let Some(project) = folder.ancestors().find(|folder| is_project(folder)) {
        return vec![project.into()];
    }
    let mut found = Vec::new();
    let mut left = MAX_LOOKED_AT;
    let mut level = vec![folder];
    for _ in 0..2 {
        let mut next = Vec::new();
        for inner in level
            .iter()
            .flat_map(|folder| folders_in(folder))
            .take(left)
        {
            left -= 1;
            match is_project(&inner) {
                true => found.push(inner),
                false => next.push(inner),
            }
        }
        level = next;
    }
    found.sort();
    found.truncate(MAX_NEARBY);
    found
}

fn is_project(folder: &Path) -> bool {
    folder.join(ProjectSettings::FILE).is_file()
}

/// Sorted, without links and those that hold no projects of the person.
fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let is_wanted = |entry: &fs::DirEntry| {
        let name = entry.file_name();
        entry.file_type().is_ok_and(|kind| kind.is_dir())
            && !name.as_encoded_bytes().starts_with(b".")
            && name != "target"
            && name != "node_modules"
    };
    let folders = entries.flatten().filter(is_wanted);
    let mut folders: Vec<_> = folders.map(|entry| entry.path()).collect();
    folders.sort();
    folders
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::announce::tests::Temp;
    use mcp::client::Address;

    /// A window with an address has a `+` after its project, with a number to tell it from
    /// others. Others have only the project.
    fn window(text: &str) -> Announcement {
        let (project, address) = match text.split_once('+') {
            Some((project, number)) => (project, Some(number)),
            None => (text, None),
        };
        Announcement {
            project: project.into(),
            name: "game".into(),
            address: address.map(|number| Address {
                url: number.into(),
                secret: String::new(),
            }),
        }
    }

    fn describe(result: Result<Target, Unclear>) -> String {
        match result {
            Ok(Target::Window(window)) => {
                let url = window.address.unwrap().url;
                format!("window {}+{url}", window.project.display())
            }
            Ok(Target::Alone(project)) => format!("alone {}", project.display()),
            Err(Unclear::Closed(project)) => format!("closed {}", project.display()),
            Err(Unclear::Several(projects)) => {
                let projects: Vec<_> = projects.iter().map(|p| p.to_str().unwrap()).collect();
                format!("several {}", projects.join(" "))
            }
            Err(Unclear::Nothing) => "nothing".into(),
        }
    }

    #[test]
    fn the_rules_decide_in_their_order() {
        // Where the agent runs, what was chosen, the last one, open windows, nearby ones.
        #[rustfmt::skip]
        let table = [
            // The chosen one wins over everything.
            ("/w/a", "/w/b", "/w/c", "/w/a+1 /w/b+2", "/w/a", "window /w/b+2"),
            ("/w/a", "/w/b", "/w/c", "/w/a+1 /w/b", "/w/a", "closed /w/b"),
            ("/w/a", "/w/b", "/w/c", "/w/a+1", "/w/a", "alone /w/b"),
            // Then the one around the agent, and the nearest of them.
            ("/w/a", "", "/w/c", "/w/b+1 /w/a+2 /w/c+3", "/w/a", "window /w/a+2"),
            ("/w/a/maps", "", "/w/c", "/w/b+1", "/w/a", "alone /w/a"),
            ("/w/a/maps", "", "", "/w/a /w/b+1", "/w/a", "closed /w/a"),
            ("/w/a/b/maps", "", "", "", "/w/a /w/a/b /w", "alone /w/a/b"),
            ("/w/ab", "", "", "/w/b+1", "/w/a", "window /w/b+1"),
            // Of two windows with one project, the one with an address counts.
            ("/w/a", "", "", "/w/a /w/a+2 /w/a+3", "/w/a", "window /w/a+2"),
            // Then the only window.
            ("/w", "", "/w/c", "/x/a+1", "/w/b /w/c", "window /x/a+1"),
            ("/w", "", "", "/x/a+1 /x/a+2 /x/b", "", "window /x/a+1"),
            // Those below the agent come first.
            ("/w", "", "/x/a", "/x/a+1 /w/b+2", "", "window /w/b+2"),
            ("/w", "", "/x/a", "/x/a+1 /w/c+2 /w/b+3", "", "several /w/b /w/c"),
            // Of several windows, the last one.
            ("/w", "", "/x/b", "/x/a+1 /x/b+2", "", "window /x/b+2"),
            ("/w", "", "/x/c", "/x/b+1 /x/a+2 /x/b+3", "", "several /x/a /x/b"),
            ("/w", "", "/x/c", "/x/b+1 /x/a+2 /x/c", "", "several /x/a /x/b"),
            ("/w", "", "", "/w/d+1 /w/c+2", "/w/d /w/b /w/a", "several /w/c /w/d /w/a /w/b"),
            // Without a window for agents, the last one.
            ("/w", "", "/x/a", "", "/w/b", "alone /x/a"),
            ("/w", "", "/x/a", "/x/a", "/w/b", "closed /x/a"),
            // Then what is nearby.
            ("/w", "", "", "/x/a", "/w/b", "alone /w/b"),
            ("/w", "", "", "/w/b", "/w/b", "closed /w/b"),
            ("/w", "", "", "/x/a", "/w/c /w/b /w/c", "several /w/b /w/c"),
            // Then a window that lets no agents in.
            ("/w", "", "", "/x/b /x/a", "", "closed /x/b"),
            ("/w", "", "", "", "", "nothing"),
        ];
        for (started_in, chosen, last, open, nearby, expected) in table {
            let path = |text: &'static str| (!text.is_empty()).then_some(Path::new(text));
            let open: Vec<_> = open.split_whitespace().map(window).collect();
            let nearby: Vec<_> = nearby.split_whitespace().map(PathBuf::from).collect();
            let result = choose(&Situation {
                started_in: Path::new(started_in),
                chosen: path(chosen),
                last: path(last),
                open: &open,
                nearby: &nearby,
            });
            let row = (started_in, chosen, last, expected);
            assert_eq!(describe(result), expected, "{row:?}");
        }
    }

    fn make_project(folder: &Path) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(ProjectSettings::FILE), "").unwrap();
    }

    #[test]
    fn the_project_around_a_folder_is_nearby() {
        let temp = Temp::new("around");
        let outer = temp.0.join("outer");
        let inner = outer.join("inner");
        make_project(&outer);
        make_project(&inner);
        fs::create_dir_all(inner.join("maps/old")).unwrap();
        assert_eq!(nearby(&inner.join("maps/old")), [&*inner]);
        assert_eq!(nearby(&inner), [&*inner]);
        assert_eq!(nearby(&outer), [&*outer]);
        assert_eq!(nearby(&inner.join("maps/../..")), [outer]);
    }

    #[test]
    fn projects_below_a_folder_are_nearby() {
        let temp = Temp::new("below");
        for name in [
            "b",
            "b/inside",
            "games/a",
            "games/old/too-deep",
            ".hidden",
            "target/x",
            "node_modules",
        ] {
            make_project(&temp.0.join(name));
        }
        fs::create_dir_all(temp.0.join("c").join(ProjectSettings::FILE)).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(temp.0.join("b"), temp.0.join("link")).unwrap();
        assert_eq!(nearby(&temp.0), ["b", "games/a"].map(|n| temp.0.join(n)));
        assert!(nearby(&temp.0.join("missing")).is_empty());
    }

    #[test]
    fn it_stops_looking_in_time() {
        let temp = Temp::new("many-folders");
        for n in 0..MAX_NEARBY + 1 {
            make_project(&temp.0.join(format!("a/{n:04}")));
        }
        let found = nearby(&temp.0);
        assert_eq!(found.len(), MAX_NEARBY);
        assert_eq!(found[0], temp.0.join("a/0000"));

        for n in 0..MAX_LOOKED_AT {
            fs::create_dir(temp.0.join(format!("b{n:04}"))).unwrap();
        }
        make_project(&temp.0.join("c"));
        assert!(nearby(&temp.0).is_empty());
    }
}
