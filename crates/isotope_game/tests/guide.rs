// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Follows `docs/getting-started.md` from the first line to the last, as a reader would:
//! saves its files where it says, and runs its commands in their order.

use commands::Commands;
use isotope_editor::command_line::{self, Asked};
use isotope_game::{MODULES, Options, Shell};
use platform_api::{Event, Key, Platform, WindowOptions};
use platform_test::Scripted;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const GUIDE: &str = include_str!("../../../docs/getting-started.md");

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The blocks of code, each with its language and the paragraph before it.
fn blocks(text: &str) -> Vec<(&str, &str, &str)> {
    let mut parts = text.split("```");
    let mut before = parts.next().unwrap();
    let mut blocks = Vec::new();
    while let (Some(block), Some(after)) = (parts.next(), parts.next()) {
        let (language, code) = block.split_once('\n').unwrap();
        let paragraph = before.trim_end().rsplit("\n\n").next().unwrap();
        blocks.push((language, paragraph, code));
        before = after;
    }
    blocks
}

/// The file that the paragraph tells the reader to save or replace.
fn file(paragraph: &str) -> Option<&str> {
    let names = paragraph.split('`').skip(1).step_by(2);
    let mut files = names.filter(|name| {
        [".map", ".luau", ".toml", ".json"]
            .iter()
            .any(|ending| name.ends_with(ending))
    });
    files.next()
}

/// Runs a line of the guide, and returns what the command answers as JSON.
fn run(commands: &Commands, workspace: &Path, line: &str) -> Value {
    let (line, input) = line.split_once(" < ").unwrap_or((line, ""));
    // Quotes are only around names, and not inside of words.
    let parts = line.split('"').enumerate();
    let mut args: Vec<String> = parts
        .flat_map(|(i, part)| match i % 2 {
            0 => part.split_whitespace().map(String::from).collect(),
            _ => vec![part.to_string()],
        })
        .skip(1)
        .collect();
    args.extend(["--workspace".into(), workspace.to_str().unwrap().into()]);
    if args[0] == "export-game" {
        args.extend(["--programs".into(), "programs".into()]);
    }
    let stdin = match input {
        "" => Vec::new(),
        file => fs::read(workspace.join(file)).unwrap(),
    };
    let asked = command_line::parse(args, commands, &stdin[..]);
    let Asked::Run(mut request) = asked.unwrap_or_else(|error| panic!("{line}: {error}")) else {
        panic!("{line} runs no command");
    };
    request.json = true;
    let mut context = isotope_editor::context(workspace.into());
    let answer = command_line::run(commands, &mut context, request);
    assert_eq!(answer.code, 0, "{line}: {}", answer.text);
    serde_json::from_str(&answer.text).unwrap()
}

/// Presses a key in the start menu of the project, and says whether a game runs after that.
fn plays_after(key: Key, project: &Path) -> bool {
    let platform = Scripted {
        frame_time: Duration::from_millis(16),
        frames: 400,
        events: vec![
            (5, Event::Key { key, pressed: true }),
            (
                6,
                Event::Key {
                    key,
                    pressed: false,
                },
            ),
        ],
        scale: 1.0,
    };
    let modules: [&dyn modules::Module; 7] = [
        &render_soft::SoftModule,
        &platform,
        &audio_silent::SilentModule,
        &net_memory::MemoryModule,
        &physics_classic::ClassicModule,
        &map_text::TextModule,
        &script_luau::LuauModule,
    ];
    let mut registry = modules::assemble(&modules).unwrap();
    let project = project::open(project, &modules::names(MODULES)).unwrap();
    let options = Options {
        settings: settings::Settings::open(None, Some(&project)).unwrap(),
        maps: content::Maps {
            project: Some(project),
        },
        ..Options::default()
    };
    let mut shell = Shell::new(&mut registry, options, |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
        icon: None,
    };
    platform.run(window, &mut shell).unwrap();
    shell.client().session().is_some()
}

#[test]
fn whoever_follows_the_guide_has_a_game() {
    let name = format!("isotope-guide-{}", std::process::id());
    let temp = Temp(std::env::temp_dir().join(name));
    let workspace = &temp.0;
    fs::create_dir_all(workspace.join("programs")).unwrap();
    let game = env!("CARGO_BIN_EXE_isotope-game");
    fs::copy(game, workspace.join("programs/game")).unwrap();

    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    let mut answers = Vec::new();
    let guide = GUIDE.replace("\r\n", "\n");
    for (language, paragraph, code) in blocks(&guide) {
        if language != "sh" {
            if language != "powershell" {
                let file = file(paragraph);
                let file = file.unwrap_or_else(|| panic!("where does this go? {paragraph}"));
                let path = workspace.join(file);
                fs::write(&path, code).unwrap_or_else(|error| panic!("{file}: {error}"));
            }
            continue;
        }
        for line in code
            .lines()
            .filter(|line| line.starts_with("./isotope-editor "))
        {
            // These show help, need a window, and need a server program.
            let is_skipped = ["--help", "--edit", "--server"].map(|option| line.contains(option));
            if is_skipped == [false; 3] {
                answers.push((line, run(&commands, workspace, line)));
            }
        }
    }
    let answers_to = |command: &str| -> Vec<&Value> {
        let start = format!("./isotope-editor {command} ");
        let of_command = answers.iter().filter(|(line, _)| line.starts_with(&start));
        of_command.map(|(_, answer)| answer).collect()
    };
    let none = Value::Array(Vec::new());

    // The scripts are only written after the first time.
    let compiled = answers_to("compile-map");
    assert_ne!(compiled[0]["warnings"], none);
    assert_eq!(compiled[1]["warnings"], none);
    assert_eq!(answers_to("check-project")[0]["warnings"], none);

    let pressed = &answers_to("try-menu")[0]["pressed"];
    assert_eq!(pressed[0]["starts"], "maps/start.map");
    let menus = [0, 1, 2, 3].map(|i| pressed[i]["then"]["menus"][0].as_str());
    assert_eq!(menus, [None, Some("pause"), Some("pause"), Some("main")]);

    let played = answers_to("run-game")[0];
    assert_eq!(played["warnings"], none, "{played}");
    let events = played["events"].as_array().unwrap().iter();
    let events = events.map(|event| [&event["name"], &event["what"]].map(|v| v.as_str().unwrap()));
    assert_eq!(
        events.collect::<Vec<_>>(),
        [
            ["relic-1", "removed"],
            ["relic-2", "removed"],
            ["relic-3", "removed"],
            ["gate", "activated"],
            ["gate", "moved"],
            ["gate", "rested"],
            ["vault", "activated"]
        ]
    );

    // "You won!" is yellow, and nothing else is.
    let file = fs::File::open(workspace.join("vault/won.png")).unwrap();
    let mut picture = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; picture.output_buffer_size().unwrap()];
    picture.next_frame(&mut pixels).unwrap();
    let size = picture.info().bytes_per_pixel();
    let is_yellow = |p: &&[u8]| p[0] > 240 && (200..235).contains(&p[1]) && p[2] < 30;
    let yellow = pixels.chunks_exact(size).filter(is_yellow).count();
    assert!(yellow > 100, "{yellow}");

    assert!(workspace.join("vault-game/LICENSES.txt").is_file());
    let project = workspace.join("vault");
    assert!(plays_after(Key::Enter, &project));
    assert!(!plays_after(Key::Letter('A'), &project));
}
