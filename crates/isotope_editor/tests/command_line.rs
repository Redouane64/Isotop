// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How arguments become input, and errors become exit codes, for a command that
//! no program has.

use commands::{Command, Commands, Context, Error, MAX_BYTES, Problem};
use isotope_editor::command_line::{Answer, Asked, Request, or_crashed, parse, run};
use modules::{Info, Module, RegisterError, Registry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize, JsonSchema)]
struct Input {
    /// Text.
    text: Option<String>,
    /// A number.
    small_number: Option<i32>,
    /// Yes or no.
    #[serde(default)]
    flag: bool,
    /// Numbers.
    #[serde(default)]
    list: Vec<f32>,
}

fn commands() -> Commands {
    let mut commands = Commands::default();
    let echo = |_: &Context, input: Input| Ok(input);
    let delete = |_: &mut Context, input: Input| Ok(input);
    for command in [
        Command::read_only("echo", "Returns its input.", echo),
        Command::needs_confirmation("delete", "Deletes everything.", delete),
    ] {
        commands.register(command).unwrap();
    }
    commands
}

fn request(args: &[&str]) -> Result<Request, Error> {
    let args = args.iter().map(|arg| arg.to_string()).collect();
    match parse(args, &commands(), std::io::empty())? {
        Asked::Run(request) => Ok(request),
        Asked::Help(text) => panic!("{text}"),
        Asked::Serve { project, .. } => panic!("{project}"),
        Asked::Edit { project, .. } => panic!("{project:?}"),
        Asked::Agent => panic!("--agent"),
    }
}

fn answer(args: &[&str]) -> Answer {
    match request(args) {
        Ok(request) => run(&commands(), &mut Context::default(), request),
        Err(error) => Answer::error(&error, args.contains(&"--json")),
    }
}

#[test]
fn arguments_become_the_types_that_the_command_takes() {
    let input = |args: &[&str]| request(&[&["echo"], args].concat()).unwrap().input;
    for (args, expected) in [
        (&[][..], json!({})),
        (&["--text", "5"], json!({ "text": "5" })),
        (&["--text", "--flag"], json!({ "text": "--flag" })),
        (&["--text="], json!({ "text": "" })),
        (&["--small-number", "-5"], json!({ "small_number": -5 })),
        (&["--small_number=5"], json!({ "small_number": 5 })),
        (&["--small-number", "x"], json!({ "small_number": "x" })),
        (
            &["--flag", "--list", "[1, 2]"],
            json!({ "flag": true, "list": [1, 2] }),
        ),
        (&["--flag=false"], json!({ "flag": false })),
        (&["--other", "1"], json!({ "other": 1 })),
        (&["--input", r#"{"flag":true}"#], json!({ "flag": true })),
    ] {
        assert_eq!(input(args), expected, "{args:?}");
    }
}

#[test]
fn options_work_before_and_after_the_command() {
    for args in [
        &["--json", "--workspace", "a", "--confirm", "echo"][..],
        &["echo", "--json", "--confirm", "--workspace=a"],
    ] {
        let request = request(args).unwrap();
        assert!(request.json && request.confirmed);
        assert_eq!(request.workspace.to_str(), Some("a"));
    }
    let plain = request(&["echo"]).unwrap();
    assert!(!plain.json && !plain.confirmed);
    assert_eq!(plain.workspace.to_str(), Some("."));
}

#[test]
fn wrong_use_is_told_apart_from_failure() {
    let long = "x".repeat(MAX_BYTES + 1);
    for args in [
        &[][..],
        &["ecko"],
        &["echo", "echo"],
        &["--text", "a", "echo"],
        &["echo", "--text"],
        &["echo", "--text", "a", "--text", "b"],
        &["echo", "--small-number", "x"],
        &["echo", "--other", "1"],
        &["echo", "--json=yes"],
        &["echo", "--input", "{"],
        &["echo", "--input", "[]"],
        &["echo", "--input", "{}", "--flag"],
        &["echo", "--text", &long],
    ] {
        for json in [true, false] {
            let more: &[&str] = if json { &["--json"] } else { &[] };
            let answer = answer(&[more, args].concat());
            assert_eq!(answer.code, 2, "{}", answer.text);
            assert_eq!(answer.is_result, json);
            assert!(answer.text.len() < 1000);
            if json {
                let error: Value = serde_json::from_str(&answer.text).unwrap();
                assert!(error["message"].is_string(), "{error}");
            }
        }
    }
}

#[test]
fn a_path_as_folder_points_to_the_workspace() {
    // As `project` reports a text that breaks a rule.
    let problem = |field: &str, text: &str| Error::InvalidInput {
        problems: vec![Problem {
            field: field.into(),
            expected: "a name".into(),
            found: format!("{:?}", text.chars().take(60).collect::<String>()),
        }],
    };
    let wrong = |folder: &str, json| Answer::error(&problem("folder", folder), json);
    let general = "--folder takes only the name of a project's folder; give the folder that \
        holds it with --workspace";
    for (folder, fix) in [
        ("examples/last-train", " examples, and --folder last-train"),
        ("./my-game/", " ., and --folder my-game"),
        ("/my-game", " /, and --folder my-game"),
        (r"C:\games\my-game", r" C:\games, and --folder my-game"),
        // Nothing to copy: a name that needs quotes, none at all, and a cut one.
        ("my games/my-game", ""),
        ("games/.git", ""),
        ("/", ""),
        (&"games/".repeat(20), ""),
    ] {
        let answer = wrong(folder, false);
        assert_eq!(answer.code, 2);
        let expected = format!("fix: {general}{fix}\n");
        assert!(answer.text.ends_with(&expected), "{}", answer.text);
        let error: Value = serde_json::from_str(&wrong(folder, true).text).unwrap();
        assert_eq!(error["error"], "invalid_input");
        assert_eq!(error["fix"], format!("{general}{fix}"));
    }
    // A wrong name is no path, and other inputs may hold slashes.
    for (field, text) in [("folder", ".git"), ("output", "a/b")] {
        let answer = Answer::error(&problem(field, text), true);
        let error: Value = serde_json::from_str(&answer.text).unwrap();
        assert_eq!((answer.code, &error["fix"]), (2, &Value::Null), "{error}");
    }
}

#[test]
fn only_the_user_can_confirm() {
    let refused = answer(&["delete", "--json"]);
    assert_eq!(refused.code, 3);
    let error: Value = serde_json::from_str(&refused.text).unwrap();
    assert_eq!(error["error"], "needs_confirmation");
    assert!(error["fix"].as_str().unwrap().contains("ask the user"));
    // Not hidden in the input either.
    let hidden = answer(&["delete", "--input", r#"{"confirmed":true}"#]);
    assert_eq!(hidden.code, 2);
    assert_eq!(answer(&["delete", "--confirm"]).code, 0);
}

#[test]
fn people_get_text_that_cannot_control_their_terminal() {
    let shown = answer(&["echo", "--text", "a\u{1b}[2J\nb", "--list", "[1,2.5]"]);
    assert_eq!(
        shown.text,
        "text: a\u{fffd}[2J b\nsmall_number: none\nflag: no\nlist: 1.0 2.5\n"
    );
}

#[test]
fn a_crash_is_still_an_answer() {
    let mut commands = Commands::default();
    let crash = |_: &Context, _: Input| -> Result<Input, Error> { panic!("on purpose") };
    commands
        .register(Command::read_only("crash", "Crashes.", crash))
        .unwrap();
    let crash = |json| {
        let request = Request {
            command: "crash".into(),
            input: json!({}),
            workspace: ".".into(),
            json,
            confirmed: false,
            until_input_ends: false,
        };
        or_crashed(json, || run(&commands, &mut Context::default(), request))
    };
    let answer = crash(true);
    assert!(answer.is_result);
    assert_eq!((answer.code, answer.text.lines().count()), (101, 1));
    let error: Value = serde_json::from_str(&answer.text).unwrap();
    assert_eq!(error["error"], "crashed");
    let answer = crash(false);
    assert_eq!((answer.code, answer.text.as_str()), (101, ""));
}

struct Greeter;

impl Module for Greeter {
    fn info(&self) -> Info {
        Info {
            name: "greeter",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let greet = Command::read_only("greet", "Says hello.", |_, _: Input| Ok("hello"));
        Ok(registry.slot::<Commands>().register(greet)?)
    }
}

#[test]
fn commands_of_a_module_appear_by_themselves() {
    let mut registry = modules::assemble(&[&Greeter]).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    for name in ["greet", "create-project", "screenshot"] {
        assert!(commands.list().any(|info| info.name == name), "{name}");
    }
}

/// `--input` would be needed for such an input, which nobody would expect.
#[test]
fn no_command_has_an_input_with_the_name_of_an_option() {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    for info in commands.list() {
        for option in [
            "workspace",
            "input",
            "json",
            "confirm",
            "until_input_ends",
            "help",
            "edit",
        ] {
            let taken = &info.input_schema["properties"][option];
            assert!(taken.is_null(), "{} has an input {option}", info.name);
        }
    }
}

#[test]
fn agents_connect_only_when_asked_and_with_no_calls_confirmed() {
    let ask = |args: &[&str]| {
        let args = args.iter().map(|arg| arg.to_string()).collect();
        parse(args, &commands(), std::io::empty())
    };
    let asked = ask(&["--workspace", "projects", "--mcp", "game", "--json"]);
    assert!(matches!(
        asked,
        Ok(Asked::Serve { project, workspace, json: true })
            if project == "game" && workspace.as_os_str() == "projects"
    ));
    for args in [
        &["--mcp"][..],
        &["--mcp", "game", "--confirm"],
        &["--agent", "--mcp", "game"],
        &["--agent", "--json"],
        &["--agent", "echo"],
        &["--mcp", "game", "echo"],
        &["--mcp", "game", "--input", "{}"],
        &["--mcp", "game", "--mcp", "other"],
        &["--edit", "--mcp", "game"],
        &["--edit", "--edit"],
        &["--edit", "game", "echo"],
        &["--edit", "game", "--mcp", "game"],
        &["--edit", "game", "--edit", "other"],
    ] {
        assert!(
            matches!(ask(args), Err(Error::InvalidInput { .. })),
            "{args:?}"
        );
    }
}

#[test]
fn the_window_opens_with_a_project_or_without() {
    let ask = |args: &[&str]| {
        let owned = args.iter().map(|arg| arg.to_string()).collect();
        match parse(owned, &commands(), std::io::empty()) {
            Ok(Asked::Edit { project, workspace }) => (project, workspace),
            _ => panic!("{args:?}"),
        }
    };
    let game = Some("game".to_string());
    assert_eq!(ask(&["--edit", "game"]), (game.clone(), ".".into()));
    assert_eq!(ask(&["--edit=game"]), (game, ".".into()));
    assert_eq!(ask(&["--edit"]), (None, ".".into()));
    let elsewhere = ["--edit", "--workspace", "projects"];
    assert_eq!(ask(&elsewhere), (None, "projects".into()));
}

#[test]
fn a_command_ends_with_its_input_only_if_it_does_not_read_it() {
    let ask = |args: &[&str]| {
        let args = args.iter().map(|arg| arg.to_string()).collect();
        parse(args, &commands(), std::io::empty())
    };
    for args in [
        ["--until-input-ends", "echo"],
        ["echo", "--until-input-ends"],
    ] {
        let Ok(Asked::Run(request)) = ask(&args) else {
            panic!("{args:?}");
        };
        assert!(request.until_input_ends);
    }
    for args in [
        &["--until-input-ends", "echo", "--input", "-"][..],
        &["--until-input-ends", "--mcp", "game"],
        &["--until-input-ends", "--edit"],
    ] {
        let asked = ask(args);
        assert!(matches!(asked, Err(Error::InvalidInput { .. })), "{args:?}");
    }
}
