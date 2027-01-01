// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Installs and removes packages from a panel. That can take minutes, so the window runs
//! these commands in the real program beside it.

mod editor;

use commands::Error;
use editor::*;
use editor_api::{Open, Panel, Panels, Request, egui};
use isotope_editor::window::Editor;
use modules::{Module, RegisterError, Registry};
use serde_json::{Value, json};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Answers = Arc<Mutex<Vec<Result<Value, Error>>>>;

/// Buttons for the commands, and the files from packages that the project has.
struct Packages(Answers);

impl Panel for Packages {
    fn name(&self) -> &str {
        "Test packages"
    }

    fn draw(&mut self, ui: &mut egui::Ui, open: &Open, requests: &mut Vec<Request>) {
        for (button, command, package) in [
            ("Install it", "install-package", "props.package"),
            (
                "Install a wrong file",
                "install-package",
                "game/isotope.toml",
            ),
            ("Remove it", "remove-package", "props"),
            (
                "Install from Git",
                "install-package",
                "https://example.com/a",
            ),
        ] {
            if ui.button(button).clicked() {
                requests.push(Request {
                    command: command.into(),
                    input: json!({ "folder": open.folder, "package": package }),
                });
            }
        }
        // Below, so that the buttons stay where they are.
        let list = open.files.list().unwrap_or_default();
        for file in list.iter().filter(|file| file.package.is_some()) {
            ui.label(format!("Has {}", file.name));
        }
    }

    fn answer(&mut self, _: &Request, result: Result<&Value, &Error>) {
        let result = result.cloned().map_err(Error::clone);
        self.0.lock().unwrap().push(result);
    }
}

struct PackagesModule(Answers);

impl Module for PackagesModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "test_packages",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let panel = Packages(self.0.clone());
        registry.slot::<Panels>().0.push(Box::new(panel));
        Ok(())
    }
}

fn has(editor: &Editor, text: &str) -> bool {
    editor.place_of(text).is_ok()
}

/// The real program writes a log, which does not belong with those of whoever tests this.
/// Only a program of its own can have another environment, so this runs the test in one.
/// Returns whether this is that program.
fn is_alone(test: &str) -> bool {
    const ALONE: &str = "ISOTOPE_APART_TEST";
    if std::env::var_os(ALONE).is_some() {
        return true;
    }
    let name = format!("isotope-apart-logs-{}-{test}", std::process::id());
    let logs = std::env::temp_dir().join(name);
    let mut alone = std::process::Command::new(std::env::current_exe().unwrap());
    alone.args(["--exact", test]);
    alone.env(ALONE, "").env("ISOTOPE_LOG_FOLDER", &logs);
    #[cfg(unix)]
    slow_git(&logs, &mut alone);
    let status = alone.status();
    assert!(status.unwrap().success());
    let _ = fs::remove_dir_all(logs);
    false
}

/// Gives a program a `git` that never ends, and writes its number beside itself.
#[cfg(unix)]
fn slow_git(folder: &std::path::Path, program: &mut std::process::Command) {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(folder).unwrap();
    let git = folder.join("git");
    fs::write(&git, "#!/bin/sh\necho $$ > \"$0.number\"\nexec sleep 600\n").unwrap();
    fs::set_permissions(git, fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::var("PATH").unwrap();
    program.env("PATH", format!("{}:{path}", folder.display()));
}

/// With `props.package` beside the project, which has a material and a script.
fn project(test: &str) -> Project {
    let mut project = Project::new(test);
    let create = json!({ "folder": "props", "author": "Zoë" });
    project.run("create-project", create);
    let folder = project.workspace.join("props");
    for (file, text) in [
        ("materials/bark.toml", "texture = \"crate\"\n"),
        (
            "scripts/lamp.luau",
            "entity_type(\"lantern\", \"Theirs\")\n",
        ),
    ] {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let bytes = packages::build(&folder, &["luau"]).unwrap().bytes;
    fs::write(project.workspace.join("props.package"), bytes).unwrap();
    project
}

/// The time of this window stands still, but not that of the command. Each frame looks
/// again, for slower computers.
fn wait_unless(is_there: bool) {
    if !is_there {
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[test]
fn the_window_goes_on_while_packages_are_installed() {
    if !is_alone("the_window_goes_on_while_packages_are_installed") {
        return;
    }
    let mut project = project("apart");
    let answers = Answers::default();
    let module = PackagesModule(answers.clone());
    let mut events = menu(5, "View", "Test packages");
    events.extend(left(20, on("Install it")));
    // It waits for the first one.
    events.extend(left(24, on("Install a wrong file")));
    let mut said = Vec::new();
    let at = |_: &mut Project, frame, editor: &mut Editor| {
        let count = answers.lock().unwrap().len();
        match frame {
            0 => editor.play_with(env!("CARGO_BIN_EXE_isotope-editor").into()),
            19 => assert!(!has(editor, "Has scripts/lamp.luau")),
            20..100 => {
                for text in [
                    "Running install-package",
                    "Running install-package, then 1 more",
                ] {
                    if has(editor, text) && !said.contains(&text) {
                        said.push(text);
                        if let Ok(folder) = std::env::var("PICTURES") {
                            save(&picture(editor), &format!("{folder}/apart-{frame}.png"));
                        }
                    }
                }
                if frame > 30 {
                    wait_unless(count == 2);
                }
            }
            109 => {
                // As after a change by Git.
                assert!(has(editor, "Has scripts/lamp.luau"));
                let refused = editor.refused().unwrap();
                assert!(refused.contains("game/isotope.toml"), "{refused}");
                assert!(!has(editor, "Running install-package"));
            }
            _ => {}
        }
    };
    project.open_adding(&[&module], Some("game"), 110, events, at);
    assert!(said.contains(&"Running install-package"), "{said:?}");
    let answers = answers.lock().unwrap();
    let [Ok(installed), Err(Error::Failed { fix, .. })] = &answers[..] else {
        panic!("{answers:?}");
    };
    assert_eq!(installed["name"], "props");
    assert_eq!(fix.as_deref(), Some("copy or download it again"));
}

#[test]
fn a_command_beside_the_window_can_ask_the_person() {
    if !is_alone("a_command_beside_the_window_can_ask_the_person") {
        return;
    }
    let mut project = project("apart-asks");
    let install = json!({ "folder": "game", "package": "props.package" });
    project.run("install-package", install);
    project.write_map(&MAP.replace("texture wall", "texture bark"));
    let package = project.workspace.join("game/packages/props.package");
    assert!(package.is_file());

    let answers = Answers::default();
    let module = PackagesModule(answers.clone());
    let mut events = menu(5, "View", "Test packages");
    events.extend(left(20, on("Remove it")));
    events.extend(left(70, on("Cancel")));
    events.extend(left(80, on("Remove it")));
    events.extend(left(130, on("Run")));
    let at = |_: &mut Project, frame, editor: &mut Editor| {
        let is_asking = has(editor, "Run remove-package?");
        let count = answers.lock().unwrap().len();
        match frame {
            0 => editor.play_with(env!("CARGO_BIN_EXE_isotope-editor").into()),
            25..69 | 85..129 => wait_unless(is_asking),
            69 | 129 => assert!(is_asking && package.is_file()),
            79 => assert!(!is_asking && count == 1 && package.is_file()),
            135..179 => wait_unless(count == 2),
            179 => assert!(!is_asking && !package.is_file()),
            _ => {}
        }
    };
    project.open_adding(&[&module], Some("game"), 180, events, at);
    let answers = answers.lock().unwrap();
    let [Err(Error::NeedsConfirmation { reason, .. }), Ok(removed)] = &answers[..] else {
        panic!("{answers:?}");
    };
    assert!(reason.as_ref().unwrap().contains("maps/test.map"));
    assert_eq!(removed["used_by"][0]["file"], "maps/test.map");
}

#[cfg(unix)]
#[test]
fn a_command_can_be_stopped() {
    if !is_alone("a_command_can_be_stopped") {
        return;
    }
    let number = std::env::var("ISOTOPE_LOG_FOLDER").unwrap() + "/git.number";
    let mut project = project("apart-stop");
    let answers = Answers::default();
    let module = PackagesModule(answers.clone());
    let mut events = menu(5, "View", "Test packages");
    events.extend(left(20, on("Install from Git")));
    events.extend(left(24, on("Install it")));
    events.extend(left(70, on("Stop")));
    let at = |_: &mut Project, frame, editor: &mut Editor| {
        let count = answers.lock().unwrap().len();
        match frame {
            0 => editor.play_with(env!("CARGO_BIN_EXE_isotope-editor").into()),
            30..69 => wait_unless(fs::read_to_string(&number).is_ok_and(|text| text.len() > 1)),
            69 => {
                assert!(has(editor, "Running install-package, then 1 more") && count == 0);
                if let Ok(folder) = std::env::var("PICTURES") {
                    save(&picture(editor), &format!("{folder}/stop.png"));
                }
            }
            80..120 => wait_unless(count == 2),
            _ => {}
        }
    };
    project.open_adding(&[&module], Some("game"), 121, events, at);
    let answers = answers.lock().unwrap();
    let [Err(stopped), Ok(installed)] = &answers[..] else {
        panic!("{answers:?}");
    };
    assert_eq!(stopped.to_string(), "install-package was stopped");
    assert_eq!(installed["name"], "props");
    let number = fs::read_to_string(number).unwrap();
    let is_running = || {
        let mut ask = std::process::Command::new("/bin/sh");
        ask.args(["-c", &format!("kill -0 {number}")]);
        ask.output().unwrap().status.success()
    };
    let is_gone = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(20));
        !is_running()
    });
    assert!(is_gone, "{number} is still running");
}

#[test]
fn a_program_that_cannot_start_is_an_error() {
    let mut project = Project::new("apart-gone");
    let answers = Answers::default();
    let module = PackagesModule(answers.clone());
    let mut events = menu(5, "View", "Test packages");
    events.extend(left(20, on("Install it")));
    project.open_adding(&[&module], Some("game"), 30, events, |_, _, editor| {
        editor.play_with("no-such-program".into());
    });
    let answers = answers.lock().unwrap();
    let [Err(error)] = &answers[..] else {
        panic!("{answers:?}");
    };
    let error = error.to_string();
    assert!(error.starts_with("install-package can't start"), "{error}");
}
