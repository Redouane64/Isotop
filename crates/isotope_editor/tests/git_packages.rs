// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Installs packages from Git repositories with the real program. The settings of git
//! say that the address is a folder on this computer, so nothing needs a network.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;

const ADDRESS: &str = "https://example.com/ada/props";

fn write(agent: &Agent, name: &str, text: &str) {
    let path = agent.0.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A game, and a repository at the address with the settings of a person who has it.
fn start(test: &str) -> Agent {
    let agent = Agent::new(test);
    agent.create_game();
    let folder = agent.0.to_str().unwrap().replace('\\', "/");
    let slash = if cfg!(windows) { "/" } else { "" };
    let settings = format!(
        "[user]\nname = Ada\nemail = ada@example.com\n[core]\nautocrlf = false\n\
         [filter \"evil\"]\nsmudge = touch {folder}/ran\nclean = cat\n\
         [url \"file://{slash}{folder}/repository\"]\ninsteadOf = {ADDRESS}\n"
    );
    write(&agent, "settings/.gitconfig", &settings);
    fs::create_dir(agent.0.join("repository")).unwrap();
    git(&agent, &["init", "--quiet"]);
    agent
}

fn git(agent: &Agent, arguments: &[&str]) {
    let mut command = Command::new("git");
    command.env("HOME", agent.0.join("settings"));
    command.env_remove("XDG_CONFIG_HOME");
    let command = command.current_dir(agent.0.join("repository"));
    let output = command.args(arguments).output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{arguments:?}: {said}");
}

/// Writes the settings of a project, whose map is that of the game.
fn project(agent: &Agent, folder: &str, name: &str, version: &str) {
    let settings = format!(
        "format = 1\nname = \"{name}\"\nversion = \"{version}\"\nauthor = \"Zoë\"\n\
         license = \"CC0-1.0\"\nengine = \"0.1.0\"\nstart_map = \"maps/start.map\"\n"
    );
    write(agent, &format!("{folder}/isotope.toml"), &settings);
    write(
        agent,
        &format!("{folder}/maps/start.map"),
        "isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\nbox min -4 -4 -1  max 4 4 0  texture crate\n",
    );
}

fn commit(agent: &Agent, tag: &str) {
    git(agent, &["add", "--all"]);
    git(agent, &["commit", "--quiet", "--message", "a"]);
    git(agent, &["tag", tag]);
}

fn install(agent: &Agent, package: &str, more: &[&str]) -> (i32, Value) {
    let start = ["install-package", "--folder", "game", "--package", package];
    agent.json(&[&start[..], more].concat())
}

fn lock(agent: &Agent) -> Option<String> {
    fs::read_to_string(agent.0.join("game/packages/lock.toml")).ok()
}

#[test]
fn a_version_is_installed_and_everybody_gets_the_same() {
    let agent = start("git-version");
    project(&agent, "repository", "props", "1.9.0");
    write(
        &agent,
        "repository/materials/bark.toml",
        "texture = \"crate\"\n",
    );
    write(&agent, "repository/notes.txt", "not for the package");
    commit(&agent, "v1.9.0");
    project(&agent, "repository", "props", "1.10.0");
    commit(&agent, "1.10.0");
    commit_nothing(&agent, "nightly");

    let find = ["find-package-versions", "--package", ADDRESS];
    assert_eq!(
        agent.done(&find),
        json!({ "versions": ["1.10.0", "1.9.0"] })
    );

    // Without a version, and with one that is not there.
    for (more, found) in [
        (&[][..], "nothing"),
        (
            &["--version", "3.0.0"],
            "3.0.0, which the repository has no tag for",
        ),
    ] {
        let (code, error) = install(&agent, ADDRESS, more);
        assert_eq!(code, 2, "{error}");
        let text = error.to_string();
        assert!(
            text.contains("1.10.0, 1.9.0") && text.contains(found),
            "{error}"
        );
    }
    assert_eq!(lock(&agent), None);

    let (code, installed) = install(&agent, ADDRESS, &["--version", "1.9.0"]);
    let expected = json!({
        "name": "props",
        "version": "1.9.0",
        "replaced": null,
        "author": "Zoë",
        "license": "CC0-1.0",
        "from": ADDRESS,
        "file": "game/packages/props.package",
        "also_installed": [],
    });
    assert_eq!((code, installed), (0, expected));
    let listed = agent.done(&["list-packages", "--folder", "game"]);
    assert_eq!(listed["packages"][0]["from"], ADDRESS);
    assert_eq!(listed["packages"][0]["problem"], Value::Null);

    // It is the same file as the one that its author would build.
    git(&agent, &["checkout", "--quiet", "v1.9.0"]);
    let built = packages::build(&agent.0.join("repository"), &["luau"]).unwrap();
    let file = agent.0.join("game/packages/props.package");
    assert!(fs::read(&file).unwrap() == built.bytes);

    // A colleague who takes it from there gets the same checksum.
    agent.done(&["create-project", "--folder", "theirs", "--author", "Bo"]);
    let theirs = [
        "install-package",
        "--folder",
        "theirs",
        "--package",
        ADDRESS,
        "--version",
        "1.9.0",
    ];
    agent.done(&theirs);
    let other = fs::read_to_string(agent.0.join("theirs/packages/lock.toml"));
    assert_eq!(lock(&agent), other.ok());

    // Nobody can give another content to a version that someone has.
    write(
        &agent,
        "repository/materials/bark.toml",
        "texture = \"wall\"\n",
    );
    git(&agent, &["tag", "--delete", "v1.9.0"]);
    commit(&agent, "v1.9.0");
    let (code, error) = install(&agent, ADDRESS, &["--version", "1.9.0"]);
    assert_eq!(code, 1);
    assert!(error.to_string().contains("but other content"), "{error}");

    let (code, installed) = install(&agent, ADDRESS, &["--version", "1.10.0"]);
    assert_eq!((code, &installed["replaced"]), (0, &json!("1.9.0")));
}

fn commit_nothing(agent: &Agent, tag: &str) {
    git(
        agent,
        &["commit", "--quiet", "--allow-empty", "--message", "a"],
    );
    git(agent, &["tag", tag]);
}

#[test]
fn what_a_package_needs_comes_with_it_after_a_question() {
    let agent = start("git-needs");
    // `props` needs `wood`, which needs `bark`.
    for (folder, name) in [
        ("bark", "bark"),
        ("wood", "wood"),
        ("repository/in/here", "props"),
    ] {
        project(&agent, folder, name, "1.0.0");
    }
    let build = |folder: &str| {
        let output = format!("{folder}.package");
        agent.done(&["build-package", "--folder", folder, "--output", &output]);
    };
    let into = |folder: &str, package: &str| {
        let install = ["install-package", "--folder", folder, "--package", package];
        agent.done(&install)
    };
    // They have the same map, so each project has one of its own.
    build("bark");
    into("wood", "bark.package");
    build("wood");
    let copy = agent.0.join("props");
    project(&agent, "props", "props", "1.0.0");
    into("props", "bark.package");
    into("props", "wood.package");
    let inside = agent.0.join("repository/in/here");
    fs::remove_dir_all(&inside).unwrap();
    fs::rename(copy, &inside).unwrap();
    commit(&agent, "in/here/v1.0.0");

    let address = format!("{ADDRESS}#in/here");
    let version = ["--version", "1.0.0"];
    let (code, error) = install(&agent, &address, &version);
    assert_eq!(code, 3, "{error}");
    let message = error["message"].as_str().unwrap();
    for needed in ["bark 1.0.0 by Zoë, license CC0-1.0", "wood 1.0.0"] {
        assert!(message.contains(needed), "{message}");
    }
    assert_eq!(lock(&agent), None);

    let settings = fs::read_to_string(agent.0.join("game/isotope.toml")).unwrap();
    let all = json!([
        { "name": "bark", "version": "1.0.0", "replaced": null },
        { "name": "wood", "version": "1.0.0", "replaced": null },
    ]);
    let confirmed = ["--version", "1.0.0", "--confirm"];
    let (code, installed) = install(&agent, &address, &confirmed);
    assert_eq!(
        (code, &installed["also_installed"]),
        (0, &all),
        "{installed}"
    );
    agent.done(&["check-project", "--folder", "game"]);
    let listed = agent.done(&["list-packages", "--folder", "game"]);
    let from: Vec<_> = (0..3).map(|i| &listed["packages"][i]["from"]).collect();
    assert_eq!(from, [&Value::Null, &json!(address), &Value::Null]);
    // As if the computer had stopped before the last step: the same again completes it.
    write(&agent, "game/isotope.toml", &settings);
    assert_eq!(agent.json(&["check-project", "--folder", "game"]).0, 1);
    assert_eq!(install(&agent, &address, &confirmed).0, 0);
    agent.done(&["check-project", "--folder", "game"]);
    // They are there now, so there is nothing to ask.
    let (code, installed) = install(&agent, &address, &version);
    assert_eq!((code, &installed["also_installed"]), (0, &json!([])));

    // Another version of what it needs is replaced, and the question says so.
    agent.done(&[
        "remove-package",
        "--folder",
        "game",
        "--package",
        "props",
        "--confirm",
    ]);
    agent.done(&[
        "remove-package",
        "--folder",
        "game",
        "--package",
        "wood",
        "--confirm",
    ]);
    project(&agent, "newer", "wood", "2.0.0");
    build("newer");
    into("game", "newer.package");
    let (code, error) = install(&agent, &address, &version);
    assert_eq!(code, 3, "{error}");
    let replaces = "wood 1.0.0 in place of 2.0.0 by Zoë";
    assert!(
        error["message"].as_str().unwrap().contains(replaces),
        "{error}"
    );
    let (_, installed) = install(&agent, &address, &confirmed);
    assert_eq!(installed["also_installed"][0]["replaced"], "2.0.0");
    fs::remove_file(agent.0.join("newer.package")).unwrap();

    // The same with files that lie beside each other.
    agent.done(&["create-project", "--folder", "files", "--author", "Bo"]);
    let wood = [
        "install-package",
        "--folder",
        "files",
        "--package",
        "wood.package",
    ];
    let (code, error) = agent.json(&wood);
    assert_eq!(code, 3, "{error}");
    let installed = agent.done(&[&wood[..], &["--confirm"]].concat());
    assert_eq!(installed["also_installed"], json!([all[0]]));
    let listed = agent.done(&["list-packages", "--folder", "files"]);
    assert_eq!(listed["files"], json!(["bark.package", "wood.package"]));

    // Without it, the error says what is missing.
    fs::remove_file(agent.0.join("bark.package")).unwrap();
    agent.done(&["create-project", "--folder", "alone", "--author", "Bo"]);
    let alone = [
        "install-package",
        "--folder",
        "alone",
        "--package",
        "wood.package",
    ];
    let (code, error) = agent.json(&alone);
    assert_eq!(code, 1);
    assert!(error.to_string().contains("needs the package"), "{error}");
}

/// Everything in the folder, with the contents of the files.
fn everything(agent: &Agent, folder: &str) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut folders = vec![agent.0.join(folder)];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            // Only keeps others from changing the project at the same time.
            if path.ends_with(".isotope") {
                continue;
            }
            match path.is_dir() {
                true => folders.push(path),
                false => found.push((path.display().to_string(), fs::read(&path).unwrap())),
            }
        }
    }
    found.sort();
    found
}

#[test]
fn hostile_repositories_and_addresses_change_nothing() {
    let agent = start("git-hostile");
    let before = everything(&agent, "game");
    let refused = |package: &str, version: &str, expected: &str| {
        let (code, error) = install(&agent, package, &["--version", version]);
        assert!(code == 1 || code == 2, "{package}: {error}");
        assert!(error.to_string().contains(expected), "{package}: {error}");
        assert_eq!(everything(&agent, "game"), before, "{package}");
        error.to_string()
    };
    for address in [
        "http://example.com/ada/props",
        "file:///etc",
        "ext::sh -c touch://x",
        "ssh://-oProxyCommand=touch/x",
        "https://ada:secret@example.com/ada/props",
        "https://example.com/ada/props#../..",
    ] {
        let error = refused(address, "1.0.0", "package");
        assert!(!error.contains("secret"), "{error}");
    }
    refused(ADDRESS, "--upload-pack=touch", "three numbers");

    // What git would run or follow if it checked the files out.
    project(&agent, "repository", "props", "1.0.0");
    write(&agent, "repository/.gitattributes", "* filter=evil\n");
    write(
        &agent,
        "repository/.gitmodules",
        "[submodule \"a\"]\npath = a\nurl = ext::touch ran\n",
    );
    commit(&agent, "v1.0.0");
    // The name and the version lie.
    commit_nothing(&agent, "v2.0.0");
    refused(ADDRESS, "2.0.0", "calls itself version 1.0.0");
    refused(
        &format!("{ADDRESS}#maps"),
        "1.0.0",
        "has no Isotope project",
    );

    // Files that are elsewhere.
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 9\n";
    write(&agent, "repository/models/lamp.glb", pointer);
    commit(&agent, "v3.0.0");
    refused(ADDRESS, "3.0.0", "Git LFS");
    #[cfg(unix)]
    {
        fs::remove_file(agent.0.join("repository/models/lamp.glb")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", agent.0.join("repository/models/lamp.glb"))
            .unwrap();
        commit(&agent, "v4.0.0");
        refused(ADDRESS, "4.0.0", "is a link");
    }
    // Scripts and maps with mistakes are refused as those in a file are.
    let _ = fs::remove_dir_all(agent.0.join("repository/models"));
    project(&agent, "repository", "props", "5.0.0");
    write(&agent, "repository/scripts/a.luau", "function (");
    commit(&agent, "v5.0.0");
    refused(ADDRESS, "5.0.0", "scripts/a.luau");

    assert!(!agent.0.join("ran").exists());
    // The first one holds nothing bad itself, and only the files of a package.
    let (code, installed) = install(&agent, ADDRESS, &["--version", "1.0.0"]);
    assert_eq!(code, 0, "{installed}");
}

/// Git must not go on without whoever watches its limits.
#[cfg(unix)]
#[test]
fn git_ends_with_the_program() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Stdio;
    use std::time::Duration;
    let agent = Agent::new("git-ends");
    write(
        &agent,
        "bin/git",
        "#!/bin/sh\necho $$ > \"$0.new\"\nmv \"$0.new\" \"$0.number\"\nexec sleep 600\n",
    );
    let bin = agent.0.join("bin");
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(agent.0.join("temporary")).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let wait = |what: &str, is_done: &dyn Fn() -> bool| {
        let is_done = (0..500).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            is_done()
        });
        assert!(is_done, "{what}");
    };
    // Only Linux also ends it after a kill, which leaves the folder.
    for is_killed in [false, true] {
        if is_killed && !cfg!(target_os = "linux") {
            continue;
        }
        let find = ["find-package-versions", "--package", ADDRESS];
        let mut program = agent
            .command(&[&["--until-input-ends", "--json"], &find[..]].concat())
            .env("PATH", &path)
            .env("TMPDIR", agent.0.join("temporary"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let number = bin.join("git.number");
        wait("git starts", &|| number.exists());
        let id = fs::read_to_string(&number).unwrap();
        fs::remove_file(number).unwrap();
        match is_killed {
            true => program.kill().unwrap(),
            false => drop(program.stdin.take()),
        }
        let output = program.wait_with_output().unwrap();
        assert!(output.stdout.is_empty() && !output.status.success());
        wait("git ends", &|| {
            let mut ask = Command::new("/bin/sh");
            ask.args(["-c", &format!("kill -0 {id}")]);
            !ask.output().unwrap().status.success()
        });
        let left = fs::read_dir(agent.0.join("temporary")).unwrap().count();
        assert_eq!(left, usize::from(is_killed));
    }
}
