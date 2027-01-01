// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Looks for the program on this computer.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use outside_program::{Ended, Folder, Input};

use crate::{Blender, Problem, run};

/// The oldest that the script is tested with.
const OLDEST: Version = Version(4, 0);
/// Enough for the largest cloth that a game can use.
const TIME_LIMIT: Duration = Duration::from_secs(300);
const GET_IT: &str = "install Blender 4.0 or newer from blender.org";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}", self.0, self.1)
    }
}

/// Where a computer can have Blender.
struct Computer {
    /// The name of the program's file.
    name: &'static str,
    /// Folders that can hold the program, best first.
    folders: Vec<PathBuf>,
    /// Folders with one folder for each version, such as `Blender 4.2`.
    versions: Vec<PathBuf>,
}

impl Computer {
    fn this() -> Self {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut folders: Vec<_> = std::env::split_paths(&path).collect();
        let mut versions = Vec::new();
        if cfg!(windows) {
            for name in ["ProgramFiles", "ProgramFiles(x86)"] {
                let Some(programs) = std::env::var_os(name).map(PathBuf::from) else {
                    continue;
                };
                versions.push(programs.join("Blender Foundation"));
                folders.push(programs.join(r"Steam\steamapps\common\Blender"));
            }
        } else if cfg!(target_os = "macos") {
            let home = std::env::home_dir();
            for start in [Some(PathBuf::from("/")), home].into_iter().flatten() {
                folders.push(start.join("Applications/Blender.app/Contents/MacOS"));
            }
        } else {
            folders.push("/snap/bin".into());
        }
        Self {
            name: match () {
                () if cfg!(windows) => "blender.exe",
                () if cfg!(target_os = "macos") => "Blender",
                () => "blender",
            },
            folders,
            versions,
        }
    }

    /// Every program that could be it, best first.
    fn programs(&self) -> Vec<PathBuf> {
        // A relative folder in PATH could be that of the project.
        let folders = self.folders.iter().filter(|folder| folder.is_absolute());
        let mut found: Vec<_> = folders.map(|folder| folder.join(self.name)).collect();
        for folder in &self.versions {
            let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
            let mut versions: Vec<_> = entries
                .filter_map(|entry| {
                    let version = version(entry.file_name().to_str()?)?;
                    Some((version, entry.path().join(self.name)))
                })
                .collect();
            versions.sort();
            found.extend(versions.into_iter().rev().map(|(_, program)| program));
        }
        found.retain(|program| program.is_file());
        found
    }

    /// People can also choose the folder, or the app of macOS.
    fn chosen(&self, path: &Path) -> Option<PathBuf> {
        let within = ["", "Contents/MacOS"].map(|folder| path.join(folder).join(self.name));
        let mut all = [path.to_owned()].into_iter().chain(within);
        all.find(|program| program.is_file())
    }
}

/// Finds the program: only the one in the settings, if there is one. It is asked for its
/// version, and setting `cancel` ends that soon.
pub fn find(from_settings: Option<&Path>, cancel: &AtomicBool) -> Result<Blender, Problem> {
    choose(&Computer::this(), from_settings, |program| {
        ask(program, cancel)
    })
}

/// `ask` returns the version of a program, or why there is none.
fn choose(
    computer: &Computer,
    from_settings: Option<&Path>,
    ask: impl Fn(&Path) -> Result<Version, String>,
) -> Result<Blender, Problem> {
    let programs = match from_settings {
        None => computer.programs(),
        Some(path) => match computer.chosen(path) {
            Some(program) => vec![program],
            None => {
                return Err(Problem::new(
                    format!("there is no Blender at {}", path.display()),
                    "correct the path in the settings, or remove it to search for Blender",
                ));
            }
        },
    };
    let mut problem = Problem::new("Blender is not installed", GET_IT);
    for program in programs {
        match ask(&program) {
            Ok(version) if version >= OLDEST => {
                return Ok(Blender {
                    program,
                    version,
                    time_limit: TIME_LIMIT,
                });
            }
            Ok(version) => {
                let message = format!("the installed Blender {version} is too old");
                problem = Problem::new(message, GET_IT);
            }
            Err(reason) => {
                let message = format!(
                    "{} is not a Blender that works: {reason}",
                    program.display()
                );
                problem = Problem::new(message, GET_IT);
            }
        }
    }
    Err(problem)
}

fn ask(program: &Path, cancel: &AtomicBool) -> Result<Version, String> {
    let folder = Folder::new("blender").map_err(|e| e.to_string())?;
    let mut command = Command::new(program);
    command.arg("--version");
    let limit = Duration::from_secs(60);
    match run(command, Input::Nothing, &folder, limit, cancel) {
        Err(error) => Err(error.to_string()),
        Ok((Ended::Itself(_), output)) => output
            .lines()
            .find_map(version)
            .ok_or_else(|| "it doesn't say its version".into()),
        Ok(_) => Err("it doesn't answer".into()),
    }
}

/// Of `Blender 4.2.1 LTS`, also as the name of a folder.
fn version(text: &str) -> Option<Version> {
    let mut numbers = text.trim().strip_prefix("Blender ")?.split(['.', ' ']);
    let mut number = || numbers.next()?.parse().ok();
    Some(Version(number()?, number()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Makes empty files. What they are is in their path.
    fn computer(folder: &Folder, programs: &[&str]) -> Computer {
        for program in programs {
            let path = folder.path().join(program).join("blender");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        Computer {
            name: "blender",
            folders: vec![folder.path().join("bin"), folder.path().join("steam")],
            versions: vec![folder.path().join("all")],
        }
    }

    fn ask_folder(program: &Path) -> Result<Version, String> {
        let folder = program.parent().unwrap().file_name().unwrap();
        version(folder.to_str().unwrap()).ok_or_else(|| "broken".into())
    }

    #[test]
    fn versions_are_read() {
        for (text, expected) in [
            ("Blender 4.0.2", Some(Version(4, 0))),
            ("Blender 4.2.1 LTS", Some(Version(4, 2))),
            ("Blender 5.3\r", Some(Version(5, 3))),
            ("Blender 4.2", Some(Version(4, 2))),
            ("Blender", None),
            ("Blender Launcher", None),
            ("Blender 4", None),
            ("Blender 99999999999.1", None),
            ("blender: not found", None),
        ] {
            assert_eq!(version(text), expected, "{text}");
        }
    }

    #[test]
    fn the_newest_version_comes_first() {
        let folder = Folder::new("blender").unwrap();
        let versions = ["all/Blender 4.9", "all/Blender 3.6", "all/Blender 4.10"];
        let computer = computer(&folder, &versions);
        fs::create_dir(folder.path().join("all/Blender 9.9")).unwrap(); // It is empty.
        let blender = choose(&computer, None, ask_folder).unwrap();
        assert_eq!(blender.version, Version(4, 10));
        let expected = folder.path().join("all/Blender 4.10/blender");
        assert_eq!(blender.program, expected);
    }

    #[test]
    fn folders_come_before_versions() {
        let folder = Folder::new("blender").unwrap();
        let computer = computer(&folder, &["all/Blender 4.2", "steam", "bin"]);
        let blender = choose(&computer, None, |_| Ok(Version(5, 0))).unwrap();
        assert_eq!(blender.program, folder.path().join("bin/blender"));
    }

    #[test]
    fn a_relative_folder_is_not_searched() {
        let computer = Computer {
            name: "Cargo.toml", // It is in the folder where tests run.
            folders: vec!["".into(), ".".into()],
            versions: Vec::new(),
        };
        assert_eq!(computer.programs(), Vec::<PathBuf>::new());
    }

    /// Something that is broken or too old doesn't hide another one.
    #[test]
    fn the_search_goes_on() {
        let folder = Folder::new("blender").unwrap();
        let computer = computer(&folder, &["bin", "all/Blender 4.2"]);
        let blender = choose(&computer, None, ask_folder).unwrap();
        assert_eq!(blender.version, Version(4, 2));
    }

    #[test]
    fn a_missing_or_old_blender_is_explained() {
        let folder = Folder::new("blender").unwrap();
        let empty = computer(&folder, &[]);
        let problem = choose(&empty, None, ask_folder).unwrap_err();
        assert_eq!(problem.message, "Blender is not installed");
        assert_eq!(problem.fix, GET_IT);

        let old = computer(&folder, &["all/Blender 3.6"]);
        let problem = choose(&old, None, ask_folder).unwrap_err();
        assert_eq!(problem.message, "the installed Blender 3.6 is too old");
        assert_eq!(problem.fix, GET_IT);
    }

    /// Without looking further, because people would wonder which one it is.
    #[test]
    fn the_settings_decide() {
        let folder = Folder::new("blender").unwrap();
        let computer = computer(&folder, &["all/Blender 4.2", "all/Blender 3.6"]);
        let old = folder.path().join("all/Blender 3.6");
        for path in [&old, &old.join("blender")] {
            let problem = choose(&computer, Some(path), ask_folder).unwrap_err();
            assert!(problem.message.contains("3.6 is too old"), "{problem}");
        }
        let missing = folder.path().join("nowhere");
        let problem = choose(&computer, Some(&missing), ask_folder).unwrap_err();
        assert!(problem.message.starts_with("there is no Blender at"));

        let app = folder.path().join("Blender.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/MacOS/blender"), "").unwrap();
        let blender = choose(&computer, Some(&app), |_| Ok(Version(4, 1))).unwrap();
        assert!(blender.program.starts_with(&app));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_asked_for_its_version() {
        let folder = Folder::new("blender").unwrap();
        let program = folder.path().join("blender");
        // Another process writes it. A file that is open here can't be started if
        // another test starts something at that moment.
        let write = |script: &str| {
            let mut command = Command::new("/bin/sh");
            command.args([
                "-c",
                r#"printf '#!/bin/sh\n%s\n' "$1" > "$0"; chmod 700 "$0""#,
            ]);
            assert!(
                command
                    .arg(&program)
                    .arg(script)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        let ask = |program: &Path| super::ask(program, &AtomicBool::new(false));
        write(r#"echo warning; [ "$*" = --version ] && echo "Blender 4.2.1 LTS""#);
        assert_eq!(ask(&program), Ok(Version(4, 2)));
        write("echo hello");
        assert!(ask(&program).is_err());
        fs::write(&program, "not a program").unwrap();
        assert!(ask(&program).is_err());
    }
}
