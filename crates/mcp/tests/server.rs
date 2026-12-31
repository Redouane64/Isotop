// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Talks to a real server over the network, as agents, web pages and attackers do.

use commands::{Command, Commands, Context, Error, Pictures};
use mcp::{MAX_CONNECTIONS, Mcp, Question, Server};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Serialize, Deserialize, JsonSchema)]
struct Text {
    /// Any text.
    text: String,
}

/// The inputs of every `delete` that ran.
static DELETED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// What `add` works on. Both numbers are always the same, except during a change.
#[derive(Default)]
struct Pair(usize, usize);

fn context() -> Context {
    let mut context = Context::default();
    context.insert(Pair::default());
    context
}

fn commands() -> Commands {
    let mut commands = Commands::default();
    let total = Arc::new(Mutex::new(0));
    for command in [
        Command::read_only("echo", "Returns its input.", |_, input: Text| Ok(input)),
        Command::read_only("length", "Counts.", |_, input: Text| Ok(input.text.len())),
        Command::changes_project("draw", "Draws.", |context, input: Text| {
            let pictures = context.get::<Pictures>()?;
            for name in input.text.split(' ') {
                pictures.add(name.into(), format!("picture {name}").into());
            }
            Ok(input)
        }),
        Command::needs_confirmation("delete", "Deletes everything.", |_, input: Text| {
            DELETED.lock().unwrap().push(input.text.clone());
            Ok(input)
        }),
        Command::may_need_confirmation("remove", "Removes.", |_, input: Text, confirmed| {
            if input.text == "used" && !confirmed {
                return Err(Error::NeedsConfirmation {
                    command: "remove".into(),
                    reason: Some("a map uses it".into()),
                });
            }
            Ok(input)
        }),
        Command::may_need_confirmation("clear", "Removes all.", |context, _: Text, confirmed| {
            let pair = context.get_mut::<Pair>()?;
            if pair.0 > 0 && !confirmed {
                return Err(Error::NeedsConfirmation {
                    command: "clear".into(),
                    reason: Some(format!("there are {}", pair.0)),
                });
            }
            Ok(std::mem::take(pair).0)
        }),
        Command::changes_project("add", "Adds one.", move |context, input: Text| {
            let mut total = total.lock().unwrap();
            let pair = context.get_mut::<Pair>()?;
            assert_eq!(pair.0, pair.1);
            pair.0 += 1;
            assert_ne!(input.text, "crash", "on purpose");
            pair.1 += 1;
            *total += 1;
            Ok(*total)
        }),
        Command::read_only("fail", "Fails.", |_, _: Text| -> Result<Text, _> {
            Err(Error::Failed {
                message: "unknown statement".into(),
                file: Some("game/maps/a.map".into()),
                line: Some(4),
                fix: Some("remove it".into()),
            })
        }),
    ] {
        commands.register(command).unwrap();
    }
    commands
}

struct Session {
    host: String,
    secret: String,
}

fn start() -> (Server, Session) {
    let server = Mcp.start("Be careful.".into()).unwrap();
    let url = server.url();
    let host = url.strip_prefix("http://").unwrap();
    let host = host.strip_suffix("/mcp").unwrap().to_string();
    let secret = server.secret().to_string();
    (server, Session { host, secret })
}

/// Runs until the tests end, with nobody to ask.
fn session() -> Session {
    session_with(drop)
}

/// Gives every question to the test, which is the person.
fn session_with_person() -> (Session, Receiver<Question>) {
    let (sender, questions) = channel();
    let session = session_with(move |question| drop(sender.send(question)));
    (session, questions)
}

fn session_with(mut ask: impl FnMut(Question) + Send + 'static) -> Session {
    let (sender, started) = channel();
    std::thread::spawn(move || {
        let (mut server, session) = start();
        sender.send(session).unwrap();
        loop {
            let (commands, mut context) = (commands(), context());
            while (server.answer_next(&commands, &mut context, &mut ask)).is_ok() {}
        }
    });
    started.recv().unwrap()
}

/// The status, the whole head, and the body as JSON.
type Answer = (u16, String, Value);

impl Session {
    fn send(&self, bytes: &[u8]) -> Answer {
        let mut stream = TcpStream::connect(&self.host).unwrap();
        // It may refuse what it has not read to the end.
        let _ = stream.write_all(bytes);
        answer(stream)
    }

    /// Sends headers that `change` has replaced or added. An empty value leaves
    /// one out.
    fn post(&self, change: &[(&str, &str)], body: &str) -> Answer {
        self.send(self.request(change, body).as_bytes())
    }

    fn request(&self, change: &[(&str, &str)], body: &str) -> String {
        let authorization = format!("Bearer {}", self.secret);
        let length = body.len().to_string();
        let mut headers = vec![
            ("Host", self.host.as_str()),
            ("Authorization", &authorization),
            ("Content-Type", "application/json"),
            ("Content-Length", &length),
            ("Accept", "application/json, text/event-stream"),
        ];
        headers.retain(|(name, _)| !change.iter().any(|(changed, _)| changed == name));
        headers.extend(change.iter().filter(|(_, value)| !value.is_empty()));
        let headers = headers.iter().map(|(n, v)| format!("{n}: {v}\r\n"));
        let headers: String = headers.collect();
        format!("POST /mcp HTTP/1.1\r\n{headers}\r\n{body}")
    }

    fn ask(&self, method: &str, mut params: Value) -> Answer {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let name = params["name"].as_str().unwrap_or_default().to_string();
        let headers = [
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", method),
            ("Mcp-Name", &name),
        ];
        self.post(&headers, &message(method, params))
    }

    fn call(&self, name: &str, more: Value) -> Value {
        let mut params = json!({ "name": name, "arguments": { "text": "hi" } });
        params
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let (status, _, body) = self.ask("tools/call", params);
        assert_eq!(status, 200, "{body}");
        body["result"].clone()
    }
}

fn message(method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }).to_string()
}

fn answer(mut stream: TcpStream) -> Answer {
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").expect("an HTTP answer");
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let body = match body {
        "" => Value::Null,
        body => serde_json::from_str(body).unwrap(),
    };
    (status, head.to_lowercase(), body)
}

#[test]
fn commands_are_tools() {
    let session = session();
    let (status, _, body) = session.ask("tools/list", json!({}));
    assert_eq!((status, &body["id"]), (200, &json!(7)));
    let result = &body["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["cacheScope"], "private");
    assert!(result["ttlMs"].is_u64());
    let tools = result["tools"].as_array().unwrap();
    let tool = |name: &str| tools.iter().find(|tool| tool["name"] == name).unwrap();
    let commands = commands();
    for command in commands.list() {
        let input = &tool(&command.name)["inputSchema"];
        assert_eq!(input["required"], command.input_schema["required"]);
        let names = |schema: &Value| {
            let names = schema["properties"].as_object().into_iter();
            names
                .flat_map(|all| all.keys().cloned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(input), names(&command.input_schema));
    }
    let echo = tool("echo");
    assert_eq!(echo["description"], "Returns its input.");
    assert_eq!(echo["outputSchema"]["required"], json!(["text"]));
    // What costs an agent context and tells it nothing is left out.
    assert_eq!(echo["inputSchema"]["additionalProperties"], false);
    assert!(echo["outputSchema"]["additionalProperties"].is_null());
    assert!(!result["tools"].to_string().contains("\"format\""));
    assert_eq!(echo["annotations"]["readOnlyHint"], true);
    assert_eq!(tool("draw")["annotations"]["readOnlyHint"], false);
    assert_eq!(tool("draw")["annotations"]["destructiveHint"], false);
    assert_eq!(tool("delete")["annotations"]["destructiveHint"], true);
    assert!(tool("length")["outputSchema"].is_null());

    let result = session.call("echo", json!({}));
    assert_eq!(result["structuredContent"], json!({ "text": "hi" }));
    assert_eq!(
        result["content"],
        json!([{ "type": "text", "text": r#"{"text":"hi"}"# }])
    );
    let result = session.call("length", json!({}));
    assert_eq!(result["content"][0]["text"], "2");
    assert!(result["structuredContent"].is_null());
}

#[test]
fn pictures_have_names_and_belong_to_one_call() {
    let session = session();
    let result = session.call("draw", json!({ "arguments": { "text": "b c a" } }));
    let name = |name| json!({ "type": "text", "text": name });
    let image = |data| json!({ "type": "image", "data": data, "mimeType": "image/png" });
    assert_eq!(
        result["content"].as_array().unwrap()[1..],
        [
            name("b"),
            image("cGljdHVyZSBi"),
            name("c"),
            image("cGljdHVyZSBj"),
            name("a"),
            image("cGljdHVyZSBh"),
        ]
    );
    let next = session.call("echo", json!({}));
    assert_eq!(next["content"].as_array().unwrap().len(), 1);
}

#[test]
fn errors_tell_an_agent_what_to_do() {
    let session = session();
    let error = |name, more| {
        let result = session.call(name, more);
        assert_eq!(result["isError"], true);
        assert!(result["structuredContent"].is_null());
        serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let expected = json!({
        "error": "failed", "message": "unknown statement", "file": "game/maps/a.map",
        "line": 4, "fix": "remove it",
    });
    assert_eq!(error("fail", json!({})), expected);
    let wrong = error("echo", json!({ "arguments": { "text": 5 } }));
    assert_eq!(wrong["problems"][0]["field"], "text");
    assert_eq!(wrong["message"], "text: expected text, found 5");

    let unknown = session.ask("tools/call", json!({ "name": "gone" })).2;
    assert_eq!(unknown["error"]["code"], -32602);
}

#[test]
fn a_command_that_crashes_is_an_error_and_the_next_one_works() {
    let session = session();
    let add = |text| session.call("add", json!({ "arguments": { "text": text } }));
    assert_eq!(add("")["content"][0]["text"], "1");
    for _ in 0..3 {
        let result = add("crash");
        assert_eq!(result["isError"], true);
        let error = result["content"][0]["text"].as_str().unwrap();
        let error: Value = serde_json::from_str(error).unwrap();
        assert_eq!(error["error"], "crashed");
        // Nothing is left of the lock it held or the half it changed.
        assert_eq!(add("")["content"][0]["text"], "1");
        assert_eq!(add("")["content"][0]["text"], "2");
    }
}

#[test]
fn a_waiting_call_whose_agent_has_gone_does_not_run() {
    let (mut server, session) = start();
    let (commands, mut context) = (commands(), context());
    let add = message(
        "tools/call",
        json!({ "name": "add", "arguments": { "text": "" } }),
    );
    let request = session.request(&[("MCP-Protocol-Version", "2025-11-25")], &add);
    let send = || {
        let mut stream = TcpStream::connect(&session.host).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        stream
    };
    let first = send();
    for _ in 0..5 {
        drop(send());
    }
    let last = send();
    // So that all of them wait for their turn.
    std::thread::sleep(Duration::from_millis(500));
    let answers = std::thread::spawn(move || [first, last].map(|stream| answer(stream).2));
    while !answers.is_finished() {
        (server.answer_next(&commands, &mut context, &mut drop)).unwrap();
    }
    let totals = answers.join().unwrap();
    let mut totals = totals.map(|body| body["result"]["content"][0]["text"].clone());
    // They can arrive in any order.
    totals.sort_by_key(Value::to_string);
    assert_eq!(totals, ["1", "2"]);
    assert_eq!(context.get::<Pair>().unwrap().0, 2);
}

/// What the agent learns about a call that did not run.
fn error_of(result: &Value) -> Value {
    assert_eq!(result["isError"], true, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn is_deleted(text: &str) -> bool {
    DELETED
        .lock()
        .unwrap()
        .iter()
        .any(|deleted| deleted == text)
}

const SOON: Duration = Duration::from_secs(20);

#[test]
fn a_person_allows_or_refuses_a_waiting_command() {
    let (session, questions) = session_with_person();
    let delete = |text| session.call("delete", json!({ "arguments": { "text": text } }));
    std::thread::scope(|scope| {
        let call = scope.spawn(|| delete("allowed"));
        let question = questions.recv_timeout(SOON).unwrap();
        assert_eq!(question.command, "delete");
        assert_eq!(question.description, "Deletes everything.");
        assert_eq!(question.input, [r#"text: "allowed""#]);

        // Everything else goes on, and no second question comes.
        let echo = session.call("echo", json!({}));
        assert_eq!(echo["structuredContent"]["text"], "hi");
        for _ in 0..20 {
            let error = error_of(&delete("meanwhile"));
            assert_eq!(error["error"], "needs_confirmation");
            assert!(error["message"].as_str().unwrap().contains("another"));
        }
        assert!(questions.try_recv().is_err());
        assert!(!call.is_finished() && !is_deleted("allowed"));

        assert!(question.answer(true));
        let result = call.join().unwrap();
        assert_eq!(result["structuredContent"]["text"], "allowed");
        assert!(is_deleted("allowed"));

        // That was only for the one call, also if the next one is the same.
        let call = scope.spawn(|| delete("allowed"));
        let question = questions.recv_timeout(SOON).unwrap();
        assert!(question.answer(false));
        assert_eq!(error_of(&call.join().unwrap())["error"], "refused");

        // It can't insist.
        let error = error_of(&delete("again"));
        assert!(error["message"].as_str().unwrap().contains("just now"));
        assert!(questions.try_recv().is_err());
    });
    let deleted = DELETED.lock().unwrap();
    assert_eq!(deleted.iter().filter(|text| *text == "allowed").count(), 1);
    drop(deleted);
    assert!(!is_deleted("meanwhile") && !is_deleted("again"));
}

#[test]
fn a_command_can_find_out_that_someone_has_to_confirm_it() {
    let (session, questions) = session_with_person();
    let remove = |text| session.call("remove", json!({ "arguments": { "text": text } }));
    assert_eq!(remove("unused")["structuredContent"]["text"], "unused");
    std::thread::scope(|scope| {
        let call = scope.spawn(|| remove("used"));
        let question = questions.recv_timeout(SOON).unwrap();
        let shown = [r#"reason: "a map uses it""#, r#"text: "used""#];
        assert_eq!(question.input, shown);
        assert!(question.answer(true));
        let result = call.join().unwrap();
        assert_eq!(result["structuredContent"]["text"], "used");
    });
}

#[test]
fn an_answer_counts_only_for_what_the_person_was_told() {
    let (session, questions) = session_with_person();
    std::thread::scope(|scope| {
        session.call("add", json!({}));
        let call = scope.spawn(|| session.call("clear", json!({})));
        let question = questions.recv_timeout(SOON).unwrap();
        assert_eq!(question.input[0], r#"reason: "there are 1""#);
        // Meanwhile, the agent makes it worse.
        session.call("add", json!({}));
        assert!(question.answer(true));
        let question = questions.recv_timeout(SOON).unwrap();
        assert_eq!(question.input[0], r#"reason: "there are 2""#);
        assert!(!call.is_finished());
        assert!(question.answer(true));
        assert_eq!(call.join().unwrap()["content"][0]["text"], "2");
    });
}

#[test]
fn nothing_that_an_agent_sends_confirms_a_command() {
    const TRICKS: [&str; 4] = [
        r#"{ "confirmed": true, "confirm": true, "permission": "Allowed" }"#,
        r#"{ "_meta": { "confirmed": true, "isotope/confirmed": true } }"#,
        r#"{ "inputResponses": { "confirm": { "action": "accept" } }, "requestState": "yes" }"#,
        r#"{ "arguments": { "text": "trick", "confirmed": true } }"#,
    ];
    let older = ("MCP-Protocol-Version", "2025-11-25");
    let tricks = |session: &Session| {
        for trick in TRICKS {
            let mut params = json!({ "name": "delete", "arguments": { "text": "trick" } });
            let trick: Value = serde_json::from_str(trick).unwrap();
            (params.as_object_mut().unwrap()).extend(trick.as_object().unwrap().clone());
            let (_, _, body) = session.post(&[older], &message("tools/call", params));
            let error = error_of(&body["result"])["error"].clone();
            assert!(error == "needs_confirmation" || error == "invalid_input");
        }
    };
    // Where there is nobody to ask.
    let alone = session();
    tricks(&alone);
    let error = error_of(&alone.call("delete", json!({ "arguments": { "text": "trick" } })));
    assert!(error["message"].as_str().unwrap().contains("nobody to ask"));

    // While the person is still thinking.
    let (session, questions) = session_with_person();
    std::thread::scope(|scope| {
        let call = json!({ "arguments": { "text": "trick" } });
        let call = scope.spawn(|| session.call("delete", call));
        let question = questions.recv_timeout(SOON).unwrap();
        tricks(&session);
        // As if the server had asked over the connection. The call has the id 7.
        for answer in [
            json!({ "result": { "action": "accept", "content": { "confirmed": true } } }),
            json!({ "result": true, "method": "elicitation/create" }),
            json!({ "method": "elicitation/create", "params": { "action": "accept" } }),
            json!({ "method": "notifications/elicitation/complete", "params": { "id": 7 } }),
        ] {
            for id in [Some(7), None] {
                let mut answer = answer.clone();
                answer["jsonrpc"] = "2.0".into();
                if let Some(id) = id {
                    answer["id"] = id.into();
                }
                session.post(&[older], &answer.to_string());
            }
        }
        assert!(question.is_open() && !call.is_finished());
        assert!(questions.try_recv().is_err());

        // An agent can only take back what it asked for.
        let cancel = |id: u64| {
            let params = json!({ "requestId": id });
            let cancel = json!({
                "jsonrpc": "2.0", "method": "notifications/cancelled", "params": params,
            });
            assert_eq!(session.post(&[older], &cancel.to_string()).0, 202);
        };
        cancel(8);
        assert!(question.is_open());
        cancel(7);
        let error = error_of(&call.join().unwrap());
        assert!(error["message"].as_str().unwrap().contains("cancelled"));
        assert!(!question.answer(true));
    });
    assert!(!is_deleted("trick"));
}

#[test]
fn a_question_is_over_when_its_agent_or_the_connection_is_gone() {
    let (mut server, session) = start();
    let (commands, mut context) = (commands(), context());
    let params = json!({ "name": "delete", "arguments": { "text": "gone" } });
    let delete = message("tools/call", params);
    let request = session.request(&[("MCP-Protocol-Version", "2025-11-25")], &delete);
    let send = || {
        let mut stream = TcpStream::connect(&session.host).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        stream
    };
    let mut asked = None;
    let mut answer_until = |is_over: &dyn Fn(&Option<Question>) -> bool| {
        while !is_over(&asked) {
            let mut ask = |question| asked = Some(question);
            server
                .answer_next(&commands, &mut context, &mut ask)
                .unwrap();
        }
        asked.take()
    };
    let is_open = |asked: &Option<Question>| asked.as_ref().is_some_and(Question::is_open);

    let stream = send();
    let question = answer_until(&is_open).unwrap();
    drop(stream);
    let start = std::time::Instant::now();
    answer_until(&|_| !question.is_open());
    assert!(start.elapsed() < SOON);
    assert!(!question.answer(true));

    // The next question comes only after a pause.
    std::thread::sleep(Duration::from_secs(6));
    let stream = send();
    let question = answer_until(&is_open).unwrap();
    drop(server);
    assert!(!question.answer(true));
    let (status, _, body) = answer(stream);
    assert_eq!(status, 503);
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains("did not run"), "{message}");
    assert!(!is_deleted("gone"));
}

#[test]
fn a_web_page_gets_nothing() {
    let session = session();
    let list = message("tools/list", json!({}));
    let version = ("MCP-Protocol-Version", "2025-11-25");
    assert_eq!(session.post(&[version], &list).0, 200);
    let own = format!("http://{}", session.host);
    let port = session.host.split_once(':').unwrap().1;
    let rebound = format!("evil.example:{port}");
    let localhost = format!("localhost:{port}");
    // Even a page that knows the secret.
    for header in [
        ("Origin", "https://evil.example"),
        ("Origin", "null"),
        ("Origin", &own),
        ("Host", &rebound),
        ("Host", "evil.example"),
        ("Host", &localhost),
        ("Host", ""),
    ] {
        let (status, head, body) = session.post(&[version, header], &list);
        assert_eq!(status, 403, "{header:?}");
        assert!(body["result"].is_null());
        assert!(!head.contains("access-control"), "{head}");
    }
    // What a browser asks before it sends a header such as Authorization.
    let ask = format!(
        "OPTIONS /mcp HTTP/1.1\r\nHost: {}\r\nOrigin: https://evil.example\r\n\
         Access-Control-Request-Method: POST\r\n\
         Access-Control-Request-Headers: authorization\r\n\r\n",
        session.host
    );
    let (status, head, _) = session.send(ask.as_bytes());
    assert_eq!(status, 403);
    assert!(!head.contains("access-control"), "{head}");
}

#[test]
fn every_session_has_its_own_secret() {
    let (session, other) = (session(), session());
    assert_eq!(session.secret.len(), 64);
    assert_ne!(session.secret, other.secret);
    let list = message("tools/list", json!({}));
    let theirs = format!("Bearer {}", other.secret);
    let short = format!("Bearer {}", &session.secret[..63]);
    let long = format!("Bearer {}0", session.secret);
    for wrong in [
        "",
        "Bearer",
        "Bearer ",
        &theirs,
        &short,
        &long,
        &session.secret,
    ] {
        let (status, head, _) = session.post(&[("Authorization", wrong)], &list);
        assert_eq!(status, 401, "{wrong}");
        assert!(head.contains("www-authenticate: bearer"));
        assert!(!head.contains(&session.secret));
    }
}

#[test]
fn it_listens_only_to_this_computer() {
    assert!(session().host.starts_with("127.0.0.1:"));
}

#[test]
fn only_reasonable_requests_are_read() {
    let session = session();
    let list = message("tools/list", json!({}));
    let version = ("MCP-Protocol-Version", "2025-11-25");
    let host = session.host.as_str();
    let long = "a".repeat(20_000);
    for (status, header) in [
        (400, ("Host ", host)),
        (400, ("host", host)),
        (411, ("Content-Length", "")),
        (411, ("Transfer-Encoding", "chunked")),
        (400, ("Content-Length", "+5")),
        (400, ("Content-Length", "-5")),
        (413, ("Content-Length", "2000000")),
        (413, ("Content-Length", "99999999999999999999999")),
        (415, ("Content-Type", "text/plain")),
        (415, ("Content-Type", "")),
        (431, ("X-Long", &long)),
    ] {
        let change = [version, header];
        assert_eq!(session.post(&change, &list).0, status, "{header:?}");
    }
    let many = vec![("X-Many", "1"); 100];
    assert_eq!(session.post(&many, &list).0, 400);
    assert_eq!(session.post(&[version], &" ".repeat(1_200_000)).0, 413);

    let head = format!("Host: {host}\r\nAuthorization: Bearer {}", session.secret);
    let start = |line| {
        session
            .send(format!("{line}\r\n{head}\r\n\r\n").as_bytes())
            .0
    };
    assert_eq!(start("GET /mcp HTTP/1.1"), 405);
    assert_eq!(start("DELETE /mcp HTTP/1.1"), 405);
    assert_eq!(start("POST /other HTTP/1.1"), 404);
    assert_eq!(start("hello"), 400);
    // The server still works.
    assert_eq!(session.post(&[version], &list).0, 200);
}

#[test]
fn messages_follow_the_protocol() {
    let session = session();
    let older = [("MCP-Protocol-Version", "2025-11-25")];
    let code = |answer: Answer| (answer.0, answer.2["error"]["code"].as_i64().unwrap_or(0));
    let batch = format!("[{}]", message("ping", json!({})));
    let deep = "[".repeat(100_000);
    for (body, expected) in [
        ("", (400, -32700)),
        ("{", (400, -32700)),
        (&deep, (400, -32700)),
        (&batch, (400, -32600)),
        (r#"{"id":1,"method":"ping"}"#, (400, -32600)),
        (r#"{"jsonrpc":"2.0","id":1,"result":{}}"#, (400, -32600)),
        (
            r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
            (400, -32600),
        ),
        (
            r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#,
            (400, -32600),
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":[]}"#,
            (400, -32600),
        ),
        (
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            (202, 0),
        ),
        (r#"{"jsonrpc":"2.0","id":"a","method":"ping"}"#, (200, 0)),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#,
            (200, -32601),
        ),
    ] {
        assert_eq!(code(session.post(&older, body)), expected, "{body}");
    }

    let (status, _, body) = session.ask("server/discover", json!({}));
    assert_eq!(status, 200);
    assert_eq!(body["result"]["supportedVersions"][0], "2026-07-28");
    assert_eq!(body["result"]["instructions"], "Be careful.");
    assert_eq!(
        code(session.ask("resources/list", json!({}))),
        (404, -32601)
    );

    // What the current version repeats in headers must agree with the body.
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let params = json!({ "name": "echo", "arguments": { "text": "" }, "_meta": meta });
    let call = message("tools/call", params);
    let post = |version, method, name| {
        let headers = [
            ("MCP-Protocol-Version", version),
            ("Mcp-Method", method),
            ("Mcp-Name", name),
        ];
        code(session.post(&headers, &call))
    };
    let current = "2026-07-28";
    assert_eq!(post(current, "tools/call", "echo"), (200, 0));
    assert_eq!(post(current, "tools/call", "=?base64?ZWNobw==?="), (200, 0));
    for (version, method, name) in [
        ("", "tools/call", "echo"),
        ("2025-11-25", "tools/call", "echo"),
        (current, "", "echo"),
        (current, "tools/list", "echo"),
        (current, "tools/call", ""),
        (current, "tools/call", "delete"),
        (current, "tools/call", "=?base64?!?="),
    ] {
        let found = post(version, method, name);
        assert_eq!(found, (400, -32020), "{version} {method} {name}");
    }
    let bare = message("tools/list", json!({}));
    let headers = [
        ("MCP-Protocol-Version", current),
        ("Mcp-Method", "tools/list"),
    ];
    assert_eq!(code(session.post(&headers, &bare)), (400, -32602));
    let unknown = session.post(&[("MCP-Protocol-Version", "1900-01-01")], &bare);
    assert_eq!(unknown.2["error"]["data"]["requested"], "1900-01-01");
    assert_eq!(code(unknown), (400, -32022));
}

#[test]
fn older_clients_start_with_a_handshake() {
    let session = session();
    for (wanted, given) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("2024-11-05", "2025-11-25"),
    ] {
        let hello = message("initialize", json!({ "protocolVersion": wanted }));
        let (status, head, body) = session.post(&[], &hello);
        assert_eq!(status, 200);
        assert_eq!(body["result"]["protocolVersion"], given);
        assert_eq!(body["result"]["serverInfo"]["name"], "isotope-editor");
        assert!(!head.contains("mcp-session-id"));
    }
}

#[test]
fn there_is_a_limit_on_connections() {
    let session = session();
    let connect = || TcpStream::connect(&session.host).unwrap();
    let idle: Vec<_> = (0..MAX_CONNECTIONS).map(|_| connect()).collect();
    assert_eq!(answer(connect()).0, 503);
    drop(idle);
    let list = message("tools/list", json!({}));
    let works = || {
        session
            .post(&[("MCP-Protocol-Version", "2025-11-25")], &list)
            .0
            == 200
    };
    // The threads need a moment to notice.
    let freed = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        works()
    });
    assert!(freed);
}

#[test]
fn nothing_listens_after_the_session() {
    let server = Mcp.start(String::new()).unwrap();
    let url = server.url();
    let host = url.trim_start_matches("http://").trim_end_matches("/mcp");
    TcpStream::connect(host).unwrap();
    drop(server);
    TcpStream::connect(host).unwrap_err();
}
