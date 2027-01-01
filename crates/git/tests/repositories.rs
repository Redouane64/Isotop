// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reads real repositories, which the installed `git` makes in a temporary folder.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use git::{Entry, Fetched, Git, Kind, Problem};
use outside_program::Folder;

const ADDRESS: &str = "https://example.com/repository";

/// A repository that git finds at [`ADDRESS`], because the settings of the "person" say so.
struct Test {
    folder: Folder,
}

impl Test {
    fn new() -> Self {
        let test = Self {
            folder: Folder::new("git-test").unwrap(),
        };
        fs::create_dir(test.path("repository")).unwrap();
        fs::write(test.path("empty"), "").unwrap();
        test.settings("");
        test.git(&["init", "--quiet"]);
        test
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// Adds to the person's own settings.
    fn settings(&self, more: &str) {
        let folder = slashes(self.folder.path());
        let start = if folder.starts_with('/') { "" } else { "/" };
        let text = format!(
            "[url \"file://{start}{folder}/\"]\n\tinsteadOf = https://example.com/\n{more}"
        );
        fs::write(self.path("settings"), text).unwrap();
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.path("repository").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Runs git in the repository of the stranger.
    fn git_with(&self, arguments: &[&str], input: &[u8]) -> String {
        let mut git = Command::new("git")
            .args(arguments)
            .current_dir(self.path("repository"))
            .env("GIT_CONFIG_GLOBAL", self.path("empty"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(["AUTHOR", "COMMITTER"].map(|who| (format!("GIT_{who}_NAME"), "Ada")))
            .envs(["AUTHOR", "COMMITTER"].map(|who| (format!("GIT_{who}_EMAIL"), "a@b.c")))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        git.stdin.take().unwrap().write_all(input).unwrap();
        let output = git.wait_with_output().unwrap();
        assert!(output.status.success(), "{arguments:?}");
        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    fn git(&self, arguments: &[&str]) -> String {
        self.git_with(arguments, b"")
    }

    fn commit(&self, tag: &str) {
        self.git(&["-c", "core.autocrlf=false", "add", "--all"]);
        self.git(&["commit", "--quiet", "--allow-empty", "--message", "a"]);
        self.git(&["tag", tag]);
    }

    /// As the person has it.
    fn reader(&self) -> Git {
        let settings = self.path("settings").to_str().unwrap().to_string();
        Git {
            time_limit: Duration::from_secs(60),
            env: vec![
                ("GIT_CONFIG_GLOBAL".into(), settings),
                ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ],
            ..Git::default()
        }
    }

    fn fetch(&self, tag: &str) -> Result<Fetched, Problem> {
        self.reader().fetch(ADDRESS, tag)
    }
}

fn slashes(path: &Path) -> String {
    path.to_str().unwrap().replace('\\', "/")
}

fn paths(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.path.as_str()).collect()
}

fn refused<T>(result: Result<T, Problem>) -> Problem {
    let Err(problem) = result else {
        panic!("it was accepted");
    };
    assert!(!problem.to_string().contains(char::is_control));
    assert!(!problem.fix.is_empty());
    problem
}

#[test]
fn files_at_a_tag_are_read() {
    let test = Test::new();
    test.write("isotope.toml", "one");
    test.commit("v1.0.0");
    test.write("isotope.toml", "two\r\n");
    test.write("props/maps/a b.map", "");
    test.write("props/c.txt", "three");
    test.commit("props/v1.1.0");
    test.git(&["tag", "--annotate", "--message", "a", "v2"]);
    test.write("isotope.toml", "later");
    test.commit("later");

    let tags = test.reader().tags(ADDRESS).unwrap();
    assert_eq!(tags, ["later", "props/v1.1.0", "v1.0.0", "v2"]);

    for tag in ["props/v1.1.0", "v2"] {
        let fetched = test.fetch(tag).unwrap();
        let all = fetched.entries(None).unwrap();
        let expected = ["isotope.toml", "props/c.txt", "props/maps/a b.map"];
        assert_eq!(paths(&all), expected);
        let contents = fetched.read(&[&all[1], &all[0], &all[2], &all[1]]).unwrap();
        assert_eq!(contents, [&b"three"[..], b"two\r\n", b"", b"three"]);
        assert!(fetched.read(&[]).unwrap().is_empty());

        let props = fetched.entries(Some("props")).unwrap();
        assert_eq!(paths(&props), ["c.txt", "maps/a b.map"]);
        assert!(matches!(props[0].kind, Kind::File { bytes: 5, .. }));
        for missing in ["city", "props/c.txt"] {
            let problem = refused(fetched.entries(Some(missing)));
            let expected = format!("the repository has no folder {missing} at this tag");
            assert_eq!(problem.message, expected);
        }
        for wrong in ["", "..", "/props", "props/", "./props", "a\nb"] {
            refused(fetched.entries(Some(wrong)));
        }
    }
    let first = test.fetch("v1.0.0").unwrap();
    assert_eq!(paths(&first.entries(None).unwrap()), ["isotope.toml"]);
}

#[test]
fn failures_are_explained() {
    let test = Test::new();
    test.write("a", &"a".repeat(1000));
    test.commit("v1");

    let problem = refused(test.fetch("v2"));
    assert_eq!(problem.message, "the repository has no tag v2");
    refused(test.fetch("--upload-pack=evil"));

    let missing = "https://example.com/missing";
    for problem in [
        refused(test.reader().tags(missing)),
        refused(test.reader().fetch(missing, "v1")),
    ] {
        assert!(
            problem.message.contains("does not appear to be"),
            "{problem}"
        );
        assert!(problem.fix.contains("check the address"), "{problem}");
    }

    let mut reader = test.reader();
    reader.program = "isotope-no-such-git".into();
    let problem = refused(reader.tags(ADDRESS));
    assert_eq!(problem.message, "git is not installed");

    let mut reader = test.reader();
    reader.max_bytes = 100;
    let problem = refused(reader.fetch(ADDRESS, "v1"));
    assert!(problem.message.contains("more than"), "{problem}");

    let mut reader = test.reader();
    reader.time_limit = Duration::ZERO;
    let problem = refused(reader.fetch(ADDRESS, "v1"));
    assert!(problem.message.contains("not done after"), "{problem}");
}

/// A small download can need a lot of memory.
#[cfg(target_os = "linux")]
#[test]
fn memory_is_limited() {
    let test = Test::new();
    test.write("a", "a");
    test.commit("v1");
    let message = vec![b'a'; 300 << 20];
    let commit = test.git(&["rev-parse", "HEAD^{tree}"]);
    let commit = test.git_with(&["commit-tree", &commit], &message);
    test.git(&["tag", "huge", &commit]);

    let mut reader = test.reader();
    reader.max_memory = 250 << 20;
    assert!(reader.fetch(ADDRESS, "v1").is_ok());
    let problem = refused(reader.fetch(ADDRESS, "huge"));
    assert!(problem.message.contains("too much memory"), "{problem}");
}

/// Even when the settings of the person lead there.
#[test]
fn other_protocols_are_refused() {
    let test = Test::new();
    let mark = test.path("mark");
    test.settings(&format!(
        "[url \"ext::touch {}\"]\n\tinsteadOf = https://evil.example/\n\
         [url \"http://127.0.0.1:1/\"]\n\tinsteadOf = https://plain.example/\n\
         [protocol]\n\tallow = always\n",
        slashes(&mark)
    ));
    for address in ["https://evil.example/", "https://plain.example/a"] {
        let problem = refused(test.reader().fetch(address, "v1"));
        assert!(problem.message.contains("not allowed"), "{problem}");
    }
    assert!(!mark.exists());
}

/// Nothing of a repository runs, and none of the hooks that the person has.
#[cfg(unix)]
#[test]
fn nothing_runs() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let test = Test::new();
    let mark = test.path("mark");
    let evil = format!("touch '{}'", mark.display());
    let hooks = [test.path("repository/.git/hooks"), test.path("hooks")];
    test.write(".gitattributes", "* filter=evil diff=evil text eol=crlf\n");
    test.write(
        ".gitmodules",
        &format!(
            "[submodule \"a\"]\n\tpath = sub\n\turl = ext::{evil}\n\
             [submodule \"b\"]\n\tpath = other\n\turl = -u./evil\n"
        ),
    );
    test.write("text", "a\n");
    symlink("/etc/passwd", test.path("repository/link")).unwrap();
    test.git(&["add", "--all"]);
    let id = "1".repeat(40);
    for path in ["sub", "other"] {
        let entry = format!("160000,{id},{path}");
        test.git(&["update-index", "--add", "--cacheinfo", &entry]);
    }
    test.git(&["commit", "--quiet", "--message", "a"]);
    test.git(&["tag", "v1"]);
    for folder in &hooks {
        fs::create_dir_all(folder).unwrap();
        for name in [
            "post-checkout",
            "reference-transaction",
            "pre-auto-gc",
            "post-merge",
            "fsmonitor-watchman",
        ] {
            let path = folder.join(name);
            fs::write(&path, format!("#!/bin/sh\n{evil}\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
    test.settings(&format!(
        "[core]\n\thooksPath = {}\n[filter \"evil\"]\n\tsmudge = {evil}\n\
         [fetch]\n\trecurseSubmodules = true\n[submodule]\n\trecurse = true\n",
        hooks[1].display()
    ));

    let fetched = test.fetch("v1").unwrap();
    let entries = fetched.entries(None).unwrap();
    let kind = |path: &str| {
        let found = entries.iter().find(|entry| entry.path == path);
        found.unwrap().clone()
    };
    assert_eq!(kind("link").kind, Kind::Link);
    assert_eq!(kind("sub").kind, Kind::Repository);
    assert_eq!(kind("other").kind, Kind::Repository);
    assert_eq!(fetched.read(&[&kind("text")]).unwrap(), [b"a\n"]);
    for path in ["link", "sub"] {
        let problem = refused(fetched.read(&[&kind(path)]));
        assert_eq!(problem.message, format!("{path} is not a file"));
    }
    assert!(!mark.exists());
    // The same hooks do run when they are not turned off.
    test.git(&["update-ref", "refs/heads/other", "HEAD"]);
    assert!(mark.exists());
}

/// Names that no git would make are only reported.
#[test]
fn odd_names_are_only_names() {
    let test = Test::new();
    let id = test.git_with(&["hash-object", "-w", "--stdin"], b"evil");
    let bytes: Vec<u8> = (0..id.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&id[at..at + 2], 16).unwrap())
        .collect();
    let mut tree = Vec::new();
    for name in [
        &b"../outside"[..],
        b"..",
        b".git",
        b"/a",
        b"a\nb\tc",
        b"d\xff",
    ] {
        tree.extend(b"100644 ");
        tree.extend(name);
        tree.push(0);
        tree.extend(&bytes);
    }
    let write = ["hash-object", "-t", "tree", "--literally", "-w", "--stdin"];
    let tree = test.git_with(&write, &tree);
    let commit = test.git(&["commit-tree", "-m", "a", &tree]);
    test.git(&["tag", "v1", &commit]);

    let fetched = test.fetch("v1").unwrap();
    let entries = fetched.entries(None).unwrap();
    let expected = ["../outside", "..", ".git", "/a", "a\nb\tc", "d\\xff"];
    assert_eq!(paths(&entries), expected);
    let all: Vec<_> = entries.iter().collect();
    assert_eq!(fetched.read(&all).unwrap(), [b"evil"; 6]);
    assert!(!test.path("outside").exists());
}

/// A tag can also be on something that has no files.
#[test]
fn a_tag_without_files_is_refused() {
    let test = Test::new();
    let id = test.git_with(&["hash-object", "-w", "--stdin"], b"text");
    test.git(&["tag", "v1", &id]);
    refused(test.fetch("v1").and_then(|fetched| fetched.entries(None)));
}

/// Ssh must not wait for a password, unless the person has chosen how to run it.
#[cfg(unix)]
#[test]
fn ssh_never_asks() {
    use std::os::unix::fs::PermissionsExt;
    let test = Test::new();
    let log = test.path("log");
    fs::create_dir(test.path("bin")).unwrap();
    for name in ["ssh", "own-ssh"] {
        let path = test.path("bin").join(name);
        let script = format!(
            "#!/bin/sh\necho {name} \"$@\" >> '{}'\nexit 1\n",
            log.display()
        );
        fs::write(&path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut reader = test.reader();
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", test.path("bin").display());
    reader.env.push(("PATH".into(), path));
    let said = || {
        refused(reader.tags("ssh://git@example.com/a"));
        let said = fs::read_to_string(&log).unwrap();
        fs::remove_file(&log).unwrap();
        said
    };
    assert!(said().starts_with("ssh -oBatchMode=yes "));
    test.settings("[core]\n\tsshCommand = own-ssh\n");
    assert!(said().starts_with("own-ssh "));
}

#[test]
fn nothing_is_left_behind() {
    let test = Test::new();
    test.commit("v1");
    let id = std::process::id();
    let own = |folder: &Path| {
        let name = folder.file_name().unwrap().to_str().unwrap();
        name.starts_with(&format!("isotope-git-{id}-"))
    };
    let fetched = test.fetch("v1").unwrap();
    assert!(fetched.entries(None).unwrap().is_empty());
    drop(fetched);
    drop(test);
    // Other tests of this file may be running, and theirs are gone soon.
    let is_gone = (0..600).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        let mut entries = fs::read_dir(std::env::temp_dir()).unwrap().flatten();
        !entries.any(|entry| own(&entry.path()))
    });
    assert!(is_gone);
}
