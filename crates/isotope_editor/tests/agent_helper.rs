// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What an agent gets from its helper, while windows open, close and change their project.

use isotope_editor::agents::announce::{Announced, Announcement, announce};
use isotope_editor::agents::helper::{Options, run};
use isotope_editor::agents::remembered::remember;
use isotope_editor::serve::{Session, serve};
use mcp::Question;
use mcp::client::Address;
use mcp::presence::Present;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write, pipe};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

/// A folder of its own, with projects in `work` and the files of helpers in `agents`.
struct Place(PathBuf);

impl Place {
    fn new(name: &str, projects: &[&str]) -> Self {
        let name = format!("isotope-helper-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        for project in projects {
            let project = folder.join("work").join(project);
            fs::create_dir_all(project.join("maps")).unwrap();
            let settings = "format = 1\nstart_map = \"maps/start.map\"\nname = \"Game\"\nversion = \"1.0.0\"\nauthor = \"A\"\nlicense = \
                            \"MIT\"\nengine = \"0.1.0\"\n";
            fs::write(project.join("isotope.toml"), settings).unwrap();
            fs::write(project.join("maps/start.map"), "isotope-map 1\n").unwrap();
        }
        fs::create_dir_all(folder.join("empty")).unwrap();
        Self(folder.canonicalize().unwrap())
    }

    fn agents(&self) -> PathBuf {
        self.0.join("agents")
    }

    fn project(&self, name: &str) -> PathBuf {
        self.0.join("work").join(name)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// As a window of the editor, but without its picture.
struct Window {
    announced: Option<Announced>,
    present: Present,
    goes_on: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Window {
    /// `answer` is what the person says to every question.
    fn open(place: &Place, name: &str, answer: Option<bool>) -> Self {
        let session = Session {
            project: name.into(),
            workspace: place.0.join("work"),
            assemble: || modules::assemble(isotope_editor::MODULES),
            window: None,
            crashes: None,
        };
        let goes_on = Arc::new(AtomicBool::new(true));
        let going_on = goes_on.clone();
        let (sender, started) = channel();
        let thread = thread::spawn(move || {
            let on_start = |server: &mcp::Server| {
                let (url, secret) = (server.url(), server.secret().to_string());
                sender
                    .send((Address { url, secret }, server.present()))
                    .unwrap();
                Ok(())
            };
            // Questions without an answer stay open.
            let mut open = Vec::new();
            let ask = |question: Question| match answer {
                Some(answer) => assert!(question.answer(answer)),
                None => open.push(question),
            };
            serve(session, on_start, ask, || going_on.load(Relaxed)).unwrap();
        });
        let (address, present) = started.recv().unwrap();
        Self {
            announced: Some(announced(place, name, Some(address))),
            present,
            goes_on,
            thread: Some(thread),
        }
    }

    fn wait_for(&self, names: &[&str]) {
        let start = Instant::now();
        while self.present.names() != names {
            let found = self.present.names();
            assert!(start.elapsed() < Duration::from_secs(20), "{found:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.announced = None;
        self.goes_on.store(false, Relaxed);
        let _ = self.thread.take().unwrap().join();
    }
}

fn announced(place: &Place, name: &str, address: Option<Address>) -> Announced {
    let announcement = Announcement {
        project: place.project(name),
        name: name.into(),
        address,
    };
    announce(&place.agents(), &announcement).unwrap()
}

/// What starts the helper.
struct Agent {
    input: Option<PipeWriter>,
    output: BufReader<PipeReader>,
    thread: Option<thread::JoinHandle<()>>,
    last: u64,
}

impl Agent {
    /// Returns what the helper says about itself, too.
    fn start(place: &Place, started_in: &Path) -> (Self, String) {
        let (reader, input) = pipe().unwrap();
        let (output, writer) = pipe().unwrap();
        let options = Options {
            folder: place.agents(),
            started_in: started_in.into(),
            assemble: || modules::assemble(isotope_editor::MODULES),
            crashes: None,
        };
        let thread = thread::spawn(move || run(options, BufReader::new(reader), writer).unwrap());
        let mut agent = Self {
            input: Some(input),
            output: BufReader::new(output),
            thread: Some(thread),
            last: 0,
        };
        let hello = agent.ask(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "claude-code", "version": "1" },
            }),
        );
        agent.write(INITIALIZED);
        let about = hello["result"]["instructions"].as_str().unwrap().into();
        (agent, about)
    }

    fn write(&mut self, line: &str) {
        let input = self.input.as_mut().unwrap();
        input.write_all(format!("{line}\n").as_bytes()).unwrap();
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.last += 1;
        let message =
            json!({ "jsonrpc": "2.0", "id": self.last, "method": method, "params": params });
        self.write(&message.to_string());
        self.last
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        let answer = self.read();
        assert_eq!(answer["id"], id);
        answer
    }

    /// Whether it worked, and all texts of the answer.
    fn call(&mut self, command: &str, input: Value) -> (bool, String) {
        let answer = self.ask("tools/call", json!({ "name": command, "arguments": input }));
        let result = &answer["result"];
        let content = result["content"].as_array().unwrap_or_else(|| {
            panic!("{answer}");
        });
        let texts = content.iter().filter_map(|part| part["text"].as_str());
        let texts: Vec<_> = texts.collect();
        (result["isError"] == false, texts.join("\n"))
    }

    fn lists(&mut self, project: &str) -> (bool, String) {
        self.call("list-files", json!({ "folder": project }))
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.input = None;
        let ended = self.thread.take().unwrap().join();
        assert!(ended.is_ok() || thread::panicking());
    }
}

#[test]
fn an_agent_in_a_project_works_without_a_window_and_in_one_that_opens_and_opens_again() {
    let place = Place::new("window", &["game", "other"]);
    let (mut agent, about) = Agent::start(&place, &place.project("game").join("maps"));
    assert!(about.contains("without a window"), "{about}");
    assert!(about.contains("always give game as `folder`"), "{about}");
    let (works, text) = agent.lists("game");
    assert!(works && !text.contains("window"), "{text}");

    // The address and the secret are new each time.
    for _ in 0..2 {
        let window = Window::open(&place, "game", None);
        window.wait_for(&["claude-code"]);
        let (works, text) = agent.lists("game");
        assert!(works && text.contains("in the window"), "{text}");
        assert!(!agent.lists("game").1.contains("in the window"));
        drop(window);
        let (works, text) = agent.lists("game");
        assert!(works && text.contains("without one"), "{text}");
    }
    // Another window changes nothing for an agent inside of a project.
    let window = Window::open(&place, "other", None);
    assert!(agent.lists("game").0);
    assert!(!agent.lists("other").0);
    assert!(window.present.names().is_empty());
}

#[test]
fn an_agent_elsewhere_follows_the_window_and_never_changes_a_project_unasked() {
    let place = Place::new("follows", &["game", "other"]);
    let window = Window::open(&place, "game", None);
    let (mut agent, about) = Agent::start(&place, &place.0.join("empty"));
    assert!(about.contains("always give game as `folder`"), "{about}");
    assert!(agent.lists("game").0);
    window.wait_for(&["claude-code"]);
    drop(window);

    // The same input would be right for both.
    let window = Window::open(&place, "other", None);
    let new = json!({ "folder": "other", "file": "scripts/a.luau",
        "lines": ["entity_type(\"lantern\", \"Shines\")"],
    });
    let (works, text) = agent.call("write-file", new.clone());
    assert!(!works && text.contains("This call did nothing"), "{text}");
    assert!(text.contains("with other as folder"), "{text}");
    let file = place.project("other").join("scripts/a.luau");
    assert!(!file.exists());
    let (works, text) = agent.call("write-file", new);
    assert!(works && file.exists(), "{text}");

    // Until it chooses, it stays where it was.
    let second = Window::open(&place, "game", None);
    assert!(agent.lists("other").0);
    let (works, text) = agent.call("choose-project", json!({ "project": "game" }));
    assert!(works && text.contains("\"in_window\":true"), "{text}");
    assert!(agent.lists("game").0);
    second.wait_for(&["claude-code"]);
    window.wait_for(&[]);
    drop(agent);
    second.wait_for(&[]);
}

#[test]
fn an_agent_has_to_choose_if_it_is_not_clear() {
    let place = Place::new("unclear", &["game", "other"]);
    let (mut agent, about) = Agent::start(&place, &place.0);
    assert!(about.contains("call choose-project first"), "{about}");
    let (works, text) = agent.lists("game");
    assert!(!works && text.contains("not clear"), "{text}");
    let (works, text) = agent.call("choose-project", json!({}));
    assert!(works && text.contains("\"now\":null"), "{text}");
    for project in ["game", "other"] {
        let path = place.project(project).display().to_string();
        assert!(text.contains(&json!(path).to_string()), "{text}");
    }
    // Only those on the list.
    for wrong in ["empty", "..", "/"] {
        let (works, text) = agent.call("choose-project", json!({ "project": wrong }));
        assert!(!works, "{wrong}: {text}");
    }
    let path = place.project("other");
    assert!(agent.call("choose-project", json!({ "project": path })).0);
    assert!(agent.lists("other").0);
}

#[test]
fn an_agent_stays_out_where_the_person_wants_none() {
    let place = Place::new("closed", &["game"]);
    let (mut agent, _) = Agent::start(&place, &place.project("game"));
    let window = announced(&place, "game", None);
    let (works, text) = agent.lists("game");
    assert!(!works && text.contains("Let agents connect"), "{text}");
    drop(window);
    assert!(agent.lists("game").0);
    // Also without the window, once they said so.
    remember(&place.agents(), &place.project("game"), false).unwrap();
    let (works, text) = agent.lists("game");
    assert!(!works && text.contains("does not let agents"), "{text}");
}

#[test]
fn only_a_person_at_a_window_can_allow_what_cannot_be_undone() {
    let place = Place::new("delete", &["game"]);
    let file = place.project("game").join("maps/old.map");
    fs::write(&file, "").unwrap();
    let delete = json!({ "folder": "game", "file": "maps/old.map",
        "revision": project::revision(b""),
    });
    let (mut agent, _) = Agent::start(&place, &place.project("game"));
    let (works, text) = agent.call("delete-file", delete.clone());
    assert!(!works && text.contains("nobody to ask"), "{text}");

    // Without an answer, the agent can withdraw it, and nothing comes back.
    let window = Window::open(&place, "game", None);
    let waiting = agent.send(
        "tools/call",
        json!({ "name": "delete-file", "arguments": delete }),
    );
    thread::sleep(Duration::from_millis(300));
    let cancel = json!({ "requestId": waiting });
    let cancel = json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": cancel });
    agent.write(&cancel.to_string());
    assert!(agent.lists("game").0);
    assert!(file.exists());
    drop(window);

    let _window = Window::open(&place, "game", Some(true));
    let (works, text) = agent.call("delete-file", delete);
    assert!(works && !file.exists(), "{text}");
}

#[test]
fn every_message_gets_an_answer_that_names_it() {
    let place = Place::new("messages", &["game"]);
    let (mut agent, _) = Agent::start(&place, &place.project("game"));
    let tools = agent.ask("tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    let has = |name| tools.iter().any(|tool| tool["name"] == name);
    assert!(has("choose-project") && has("edit-map") && has("show-view"));
    assert!(!has("connect-claude-code"));
    assert!(agent.ask("ping", json!({}))["result"].is_object());
    assert_eq!(agent.ask("nonsense", json!({}))["error"]["code"], -32601);
    // Passed on, and refused there.
    let unknown = agent.ask("tools/call", json!({ "name": "nonsense" }));
    assert!(unknown["error"]["code"].is_i64(), "{unknown}");
    agent.write("nonsense");
    assert_eq!(agent.read()["error"]["code"], -32700);
    agent.write(&"a".repeat(3 << 20));
    assert!(agent.read()["error"]["message"].is_string());
    // Without a handshake, as the newest version does it.
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": { "name": "new agent", "version": "1" },
    });
    let found = agent.ask("server/discover", json!({ "_meta": meta }));
    assert!(found["result"]["instructions"].is_string(), "{found}");
    let input = json!({ "name": "list-files", "arguments": { "folder": "game" }, "_meta": meta });
    let listed = agent.ask("tools/call", input);
    assert_eq!(listed["result"]["isError"], false, "{listed}");
    assert_eq!(listed["result"]["resultType"], "complete");
}

#[test]
fn an_error_of_the_protocol_stays_as_it_is() {
    let place = Place::new("errors", &["game"]);
    let (mut agent, _) = Agent::start(&place, &place.project("game"));
    let unknown = agent.ask("tools/call", json!({ "name": "nonsense" }));
    assert_eq!(unknown["error"]["code"], -32602);
    assert!(unknown.get("result").is_none(), "{unknown}");
}

#[test]
fn calls_from_before_the_agent_knew_of_another_project_do_not_run_there() {
    let place = Place::new("unaware", &["game", "other"]);
    let window = Window::open(&place, "game", None);
    let (mut agent, _) = Agent::start(&place, &place.0.join("empty"));
    assert!(agent.lists("game").0);
    drop(window);

    let _window = Window::open(&place, "other", None);
    // The program of the agent may ask for this by itself, and not pass it on.
    agent.ask("initialize", json!({ "protocolVersion": "2025-11-25" }));
    let calls = [1001, 1002, 1003].map(|id| {
        let params = json!({ "name": "list-files", "arguments": { "folder": "other" } });
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params }).to_string()
    });
    agent.write(&calls.join("\n"));
    for _ in calls {
        let answer = agent.read();
        assert_eq!(answer["result"]["isError"], true, "{answer}");
        assert!(answer.to_string().contains("This call did nothing"));
    }
    assert!(agent.lists("other").0);
}

#[test]
fn no_in_one_window_counts_for_all_with_the_project() {
    let place = Place::new("no", &["game", "other"]);
    let window = Window::open(&place, "game", None);
    let (mut agent, _) = Agent::start(&place, &place.project("other"));
    let game = json!({ "project": place.project("game") });
    assert!(agent.call("choose-project", game.clone()).0);
    assert!(agent.lists("game").0);
    window.wait_for(&["claude-code"]);
    remember(&place.agents(), &place.project("game"), false).unwrap();
    let (works, text) = agent.lists("game");
    assert!(!works && text.contains("does not let agents"), "{text}");
    window.wait_for(&[]);

    // A choice that is refused changes nothing.
    let other = json!({ "project": place.project("other") });
    assert!(agent.call("choose-project", other).0);
    assert!(!agent.call("choose-project", game).0);
    assert!(agent.lists("other").0);
}

#[test]
fn an_agent_that_never_pauses_is_seen_too() {
    let place = Place::new("busy", &["game"]);
    let (mut agent, _) = Agent::start(&place, &place.project("game"));
    let ping = json!({ "_meta": { "io.modelcontextprotocol/clientInfo": { "name": "busy" } } });
    agent.ask("ping", ping.clone());
    let window = Window::open(&place, "game", None);
    let start = Instant::now();
    while window.present.names() != ["busy"] {
        assert!(start.elapsed() < Duration::from_secs(20));
        agent.ask("ping", ping.clone());
        thread::sleep(Duration::from_millis(10));
    }
}
