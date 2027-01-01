// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reads the files at a tag of somebody's repository, with the installed `git` program.
//!
//! The repository can come from a stranger. So its files are never checked out, which is
//! when git would run filters and hooks, follow links and fetch other repositories. They
//! are only read out of a bare copy in a private folder.

pub mod answers;
mod words;

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, BufReader, ErrorKind, Read};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub use answers::{Entry, Kind, MAX_ENTRIES};
pub use outside_program::Problem;
use outside_program::{Ended, Folder, Input, Limits, Output};

/// Of lists of tags and files.
const MAX_LIST_BYTES: u64 = 32 << 20;
/// Where a tag goes in the copy.
const PLACE: &str = "refs/isotope/it";

/// Settings of git that replace those of the person. All others stay, such as proxies and
/// how to log in.
const SETTINGS: &[&str] = &[
    // Nothing goes on in the background.
    "gc.auto=0",
    "maintenance.auto=false",
    // Always one file, instead of many small ones.
    "fetch.unpackLimit=1",
    "fetch.writeCommitGraph=false",
    // Nobody is there to answer.
    "credential.interactive=false",
    // What the copy is like.
    "init.defaultBranch=main",
    "init.defaultObjectFormat=sha1",
    "init.defaultRefFormat=files",
];

/// How to run git.
#[derive(Clone, Debug)]
pub struct Git {
    pub program: PathBuf,
    /// For a list of tags, or for a fetch and all that is read from it afterwards.
    pub time_limit: Duration,
    /// Of what a fetch downloads.
    pub max_bytes: u64,
    /// Of each process, because a small download can become something huge. Only Linux
    /// keeps to it.
    pub max_memory: u64,
    /// More variables of the environment, for tests.
    pub env: Vec<(String, String)>,
}

impl Default for Git {
    fn default() -> Self {
        Self {
            program: "git".into(),
            time_limit: Duration::from_secs(200),
            max_bytes: 1 << 30,
            max_memory: 4 << 30,
            env: Vec::new(),
        }
    }
}

impl Git {
    /// The tags of a repository, in no useful order. Those that [`is_tag`] refuses are
    /// left out.
    pub fn tags(&self, repository: &str) -> Result<Vec<String>, Problem> {
        check_address(repository)?;
        let copy = Copy::new(self)?;
        let list = ["ls-remote", "--tags", "--refs", "--", repository];
        let answer = match copy.run(&list, Vec::new(), MAX_LIST_BYTES)? {
            Answer::Done(file) => file,
            Answer::Failed(said) => return Err(words::explain(&said)),
            Answer::TooLarge => {
                return Err(Problem::new(
                    "the repository has too many tags",
                    "check its address",
                ));
            }
        };
        answers::tags(&read_list(answer)?)
    }

    /// Gets the files at a tag, without the history before it.
    pub fn fetch(&self, repository: &str, tag: &str) -> Result<Fetched, Problem> {
        check_address(repository)?;
        if !is_tag(tag) {
            return Err(Problem::new(
                "this can't be the name of a tag",
                "use letters, digits and . _ - + / only, such as v1.2.0",
            ));
        }
        let copy = Copy::new(self)?;
        let what = format!("+refs/tags/{tag}:{PLACE}");
        let fetch = [
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
            "--",
            repository,
            &what,
        ];
        match copy.run(&fetch, Vec::new(), self.max_bytes)? {
            Answer::Done(_) => Ok(Fetched(copy)),
            Answer::Failed(said) if said.contains("couldn't find remote ref") => Err(Problem::new(
                format!("the repository has no tag {tag}"),
                "choose one of its tags, or ask its author to add this one",
            )),
            Answer::Failed(said) => Err(words::explain(&said)),
            Answer::TooLarge => Err(Problem::new(
                format!(
                    "the repository has more than {} MiB at the tag {tag}",
                    self.max_bytes >> 20
                ),
                "ask its author to keep large files that the game doesn't need elsewhere",
            )),
        }
    }
}

/// The files at a tag. They are gone from the disk when this is dropped.
pub struct Fetched(Copy);

impl Fetched {
    /// All that is in a folder of the repository and the folders inside, or in all of it.
    /// The paths start at that folder.
    pub fn entries(&self, folder: Option<&str>) -> Result<Vec<Entry>, Problem> {
        let mut place = PLACE.to_string();
        if let Some(folder) = folder {
            if !is_folder(folder) {
                return Err(Problem::new(
                    "this can't be a folder in a repository",
                    "write it like examples/my-game",
                ));
            }
            place = format!("{PLACE}:{folder}");
        }
        let list = ["ls-tree", "-r", "-z", "-l", "--full-tree", &place];
        match self.0.run(&list, Vec::new(), MAX_LIST_BYTES)? {
            Answer::Done(file) => answers::entries(&read_list(file)?),
            Answer::TooLarge => Err(answers::too_many_files()),
            Answer::Failed(said) => Err(match folder {
                Some(folder) => Problem::new(
                    format!("the repository has no folder {folder} at this tag"),
                    "correct the folder after the # of the address, or choose another tag",
                ),
                None => words::explain(&said),
            }),
        }
    }

    /// The contents of these files, which are all in memory then. So look at their sizes
    /// first.
    pub fn read(&self, files: &[&Entry]) -> Result<Vec<Vec<u8>>, Problem> {
        let (mut expected, mut ids, mut total) = (Vec::new(), String::new(), 0u64);
        for file in files {
            let Kind::File { id, bytes } = &file.kind else {
                return Err(Problem::new(
                    format!("{} is not a file", file.path.escape_debug()),
                    "replace it with a file",
                ));
            };
            expected.push((id.as_str(), *bytes));
            ids.extend([id, "\n"]);
            // With the line before each.
            total = total.saturating_add(*bytes).saturating_add(200);
        }
        match (self.0).run(&["cat-file", "--batch"], ids.into(), total)? {
            Answer::Done(file) => answers::contents(BufReader::new(file), &expected),
            Answer::Failed(said) => Err(words::explain(&said)),
            Answer::TooLarge => Err(Problem::new("git returned more than there is", "try again")),
        }
    }
}

enum Answer {
    Done(File),
    /// What git said.
    Failed(String),
    TooLarge,
}

/// A private folder with an own repository.
struct Copy {
    git: Git,
    folder: Folder,
    until: Instant,
    /// Whether the person chose how git runs ssh.
    has_ssh: bool,
}

impl Copy {
    fn new(git: &Git) -> Result<Self, Problem> {
        let mut copy = Self {
            git: git.clone(),
            folder: Folder::new("git").map_err(no_folder)?,
            until: Instant::now() + git.time_limit,
            has_ssh: true,
        };
        // Without a template, which could bring hooks.
        let init = ["init", "--quiet", "--bare", "--template="];
        if let Answer::Failed(said) = copy.run(&init, Vec::new(), MAX_LIST_BYTES)? {
            return Err(words::explain(&said));
        }
        let is_set = |name: &str| {
            let own = git.env.iter().any(|(own, _)| own == name);
            own || std::env::var_os(name).is_some()
        };
        copy.has_ssh = is_set("GIT_SSH_COMMAND") || is_set("GIT_SSH") || {
            let ask = ["config", "--get", "core.sshCommand"];
            matches!(copy.run(&ask, Vec::new(), MAX_LIST_BYTES)?, Answer::Done(_))
        };
        Ok(copy)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.git.program);
        for (name, _) in std::env::vars_os() {
            if !is_kept(&name) {
                command.env_remove(name);
            }
        }
        command
            .envs(self.git.env.iter().map(|(name, value)| (name, value)))
            // Its words are understood here.
            .env("LC_ALL", "C")
            // Files are only for people who told git to use a copy of their own instead of
            // some address. Nothing here accepts the address of one.
            .env("GIT_ALLOW_PROTOCOL", "https:ssh:file")
            // Nobody is there to answer, so nothing may ask.
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("GCM_INTERACTIVE", "never")
            // Git Credential Manager would otherwise reserve more addresses than the limit
            // of the memory allows.
            .env("DOTNET_GCHeapHardLimit", "0x10000000");
        if !self.has_ssh {
            command.env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes");
        }
        // Otherwise, it would search the folders above for a repository.
        let mut own = std::ffi::OsString::from("--git-dir=");
        own.push(self.folder.path().join("repository"));
        command.arg(own);
        // Not even the hooks that the person has for all repositories. There is no such folder.
        let mut hooks = std::ffi::OsString::from("core.hooksPath=");
        hooks.push(self.folder.path().join("hooks"));
        command.arg("-c").arg(hooks);
        for setting in SETTINGS {
            command.args(["-c", setting]);
        }
        command
    }

    /// The folder may grow by `max_bytes`, together with the answer.
    fn run(&self, what: &[&str], input: Vec<u8>, max_bytes: u64) -> Result<Answer, Problem> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = self.folder.path().join(format!("answer-{number}"));
        let answer = File::create_new(&path).map_err(no_folder)?;
        let mut command = self.command();
        command.args(what);
        let limits = Limits {
            time: self.until.saturating_duration_since(Instant::now()),
            folder_bytes: Some(self.folder.size().saturating_add(max_bytes)),
            memory_bytes: Some(self.git.max_memory),
        };
        let (ended, said) = outside_program::run(
            command,
            Input::Bytes(input),
            Output::File(answer),
            &self.folder,
            limits,
            &AtomicBool::new(false),
        )
        .map_err(|error| match error.kind() {
            ErrorKind::NotFound => words::not_installed(),
            _ => Problem::new(
                format!("git can't be started: {error}"),
                "check that `git --version` works in a terminal",
            ),
        })?;
        match ended {
            Ended::Itself(status) if status.success() => {
                File::open(path).map(Answer::Done).map_err(no_folder)
            }
            Ended::Itself(_) => Ok(Answer::Failed(said)),
            Ended::TooLarge => Ok(Answer::TooLarge),
            Ended::TimeUp | Ended::Cancelled => Err(Problem::new(
                format!(
                    "git was not done after {} seconds",
                    self.git.time_limit.as_secs()
                ),
                "check your network connection and try again. \
                 If it fails again, the repository may be too large",
            )),
        }
    }
}

/// Of the variables that git knows, only those that say how to reach others. The rest
/// could lead it to another repository, or make it write somewhere.
fn is_kept(name: &OsStr) -> bool {
    // Windows doesn't care about the case.
    let name = name.to_string_lossy().to_ascii_uppercase();
    let Some(own) = name.strip_prefix("GIT_") else {
        return true;
    };
    ["SSL_", "PROXY_SSL_", "HTTP_"]
        .iter()
        .any(|start| own.starts_with(start))
        || [
            "CONFIG_GLOBAL",
            "CONFIG_SYSTEM",
            "CONFIG_NOSYSTEM",
            "EXEC_PATH",
            "SSH",
            "SSH_COMMAND",
            "SSH_VARIANT",
        ]
        .contains(&own)
}

/// Only `https://host/path` and `ssh://user@host/path`. The message doesn't repeat the
/// address, as it may hold a password.
fn check_address(address: &str) -> Result<(), Problem> {
    let refuse = |message: &str, fix: &str| Err(Problem::new(message, fix));
    let wrong = "this is not the address of a repository";
    let fix = "write it like https://host/path or ssh://git@host/path";
    if address.contains(|c: char| c.is_control() || c.is_whitespace()) {
        return refuse(wrong, "remove spaces and special characters from it");
    }
    let Some((kind @ ("https" | "ssh"), rest)) = address.split_once("://") else {
        return refuse(wrong, fix);
    };
    let Some((host, _)) = rest.split_once('/') else {
        return refuse(wrong, fix);
    };
    let (user, host) = match host.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, host),
    };
    if user.is_some_and(|user| kind == "https" || user.contains(':')) {
        return refuse(
            "the address contains a password or the name of a user",
            "remove it, and let git log in with your own settings",
        );
    }
    // Ssh takes what starts with `-` for an option. `%2d` is the same.
    let is_wrong = |part: &str| part.is_empty() || part.starts_with('-') || part.contains('%');
    if is_wrong(host) || user.is_some_and(is_wrong) {
        return refuse(wrong, fix);
    }
    Ok(())
}

/// Whether this crate accepts the name of a tag: fewer than git does, but all that
/// versions need.
pub fn is_tag(name: &str) -> bool {
    let is_part = |part: &str| {
        let safe = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
        !part.is_empty()
            && !part.starts_with(['.', '-'])
            && !part.ends_with('.')
            && !part.ends_with(".lock")
            && !part.contains("..")
            && part.chars().all(safe)
    };
    name.len() <= 200 && name.split('/').all(is_part)
}

fn is_folder(path: &str) -> bool {
    let is_part = |part| !["", ".", ".."].contains(&part);
    path.len() <= 1000 && !path.contains(char::is_control) && path.split('/').all(is_part)
}

fn read_list(answer: File) -> Result<Vec<u8>, Problem> {
    let mut bytes = Vec::new();
    let read = answer.take(MAX_LIST_BYTES).read_to_end(&mut bytes);
    read.map_err(no_folder)?;
    Ok(bytes)
}

fn no_folder(error: io::Error) -> Problem {
    Problem::new(
        format!("a temporary folder can't be used: {error}"),
        "make room on the disk",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_addresses_are_accepted() {
        for good in [
            "https://github.com/ada/city-props",
            "https://example.com:8443/a.git",
            "ssh://git@example.com:22/~ada/a",
            "ssh://example.com/-a",
        ] {
            assert_eq!(check_address(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "https://",
            "https:///a",
            "https://example.com",
            "http://example.com/a",
            "file:///a",
            "/a",
            "ext::sh -c evil",
            "git@example.com:a",
            "--upload-pack=evil",
            "https://example.com/a\nb",
            "https://example.com/a b",
            "https://token@example.com/a",
            "https://ada:secret@example.com/a",
            "ssh://ada:secret@example.com/a",
            "ssh://-oProxyCommand=evil/a",
            "ssh://%2doProxyCommand=evil/a",
            "ssh://-oProxyCommand=evil@example.com/a",
            "ssh://a@-oProxyCommand=evil/a",
        ] {
            let error = check_address(bad).expect_err(bad);
            assert!(!error.to_string().contains("secret"), "{error}");
        }
    }

    #[test]
    fn only_safe_tags_are_accepted() {
        for good in ["v1.2.0", "1.0.0-beta.1+5", "city/props/v1", "_a"] {
            assert!(is_tag(good), "{good}");
        }
        let long = "a".repeat(201);
        for bad in [
            "", "-a", "a/-b", "a/", "/a", "a//b", "a..b", ".a", "a.", "a.lock", "a b", "a:b", "a*",
            "a^{}", "a\n", "\u{e9}", "a@{1}", "a\\b", &long,
        ] {
            assert!(!is_tag(bad), "{bad}");
        }
    }

    /// Git itself says which variables lead to a repository.
    #[test]
    fn the_environment_leads_nowhere_else() {
        let output = Command::new("git")
            .args(["rev-parse", "--local-env-vars"])
            .output()
            .unwrap();
        let names = String::from_utf8(output.stdout).unwrap();
        assert!(names.lines().any(|name| name == "GIT_DIR"));
        for name in names.lines().chain([
            "GIT_TRACE",
            "GIT_TRACE2_EVENT",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_KEY_0",
            "Git_Dir",
        ]) {
            assert!(!is_kept(name.as_ref()), "{name}");
        }
        for name in ["PATH", "HTTPS_PROXY", "GIT_SSL_CAINFO", "GIT_CONFIG_GLOBAL"] {
            assert!(is_kept(name.as_ref()), "{name}");
        }
    }
}
