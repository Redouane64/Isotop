// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The program that an agent starts, and talks to over standard input and output. It
//! answers what is the same everywhere, and passes the calls of commands on.

use crate::agents::place::{Found, Places};
use crate::command_line::instructions;
use crate::crashes::CrashReports;
use crate::serve::Assemble;
use commands::{Command, Context, Error};
use mcp::client::{self, Address, Attendance, CallError, Canceller};
use mcp::http::Request;
use mcp::protocol;
use mcp::question::Permission;
use mcp::stdio::{self, Line};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// At the same time. Commands run one after the other anyway.
const MAX_CALLS: usize = 8;
/// How often it looks whether a window opened or closed.
const LOOK: Duration = Duration::from_secs(1);
const TRIES: usize = 4;

pub struct Options {
    /// From [`super::folder`].
    pub folder: PathBuf,
    /// Where the agent runs.
    pub started_in: PathBuf,
    pub assemble: Assemble,
    pub crashes: Option<CrashReports>,
}

/// What the threads share.
#[derive(Clone)]
struct Shared {
    places: Arc<Mutex<Places>>,
    calls: Arc<Mutex<Calls>>,
    output: Arc<Mutex<dyn Write + Send>>,
}

/// The calls that wait for their answer, by their id as JSON.
type Calls = HashMap<String, Call>;

#[derive(Default)]
struct Call {
    is_cancelled: bool,
    canceller: Option<Canceller>,
}

/// After a panic elsewhere, what is in there is still the best there is.
fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Returns once the input ends.
pub fn run(
    options: Options,
    mut input: impl BufRead,
    output: impl Write + Send + 'static,
) -> Result<(), Error> {
    let mut registry = (options.assemble)().map_err(Error::failed)?;
    let mut commands = crate::commands(&mut registry).map_err(Error::failed)?;
    commands.register(choose_project()).map_err(Error::failed)?;
    let shared = Shared {
        places: Arc::new(Mutex::new(Places::new(options))),
        calls: Arc::default(),
        output: Arc::new(Mutex::new(output)),
    };
    let mut context = Context::default();
    context.insert(shared.places.clone());
    let (names, new_names) = channel();
    let places = shared.places.clone();
    let thread = thread::Builder::new().name("agent is there".into());
    let attending = thread.spawn(move || attend(&places, &new_names));
    attending.map_err(Error::failed)?;

    let mut agreed = None;
    while let Some(line) = stdio::read(&mut input).map_err(Error::failed)? {
        let Line::Message(message) = line else {
            let why = "the message is too long";
            shared.write(&protocol::error(None, protocol::INVALID_REQUEST, why, None));
            continue;
        };
        let request = stdio::to_request(message, agreed.as_deref());
        let arrived = Instant::now();
        let message: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let (method, params) = (message["method"].as_str(), &message["params"]);
        if method == Some("notifications/cancelled") {
            shared.cancel(&params["requestId"]);
            continue;
        }
        if let Some(name) = name_of(params) {
            let _ = names.send(name);
        }
        let is_call = method == Some("tools/call") && params["name"] != CHOOSE;
        if is_call && let Some(id) = message.get("id").filter(|id| is_id(id)) {
            shared.start(id.clone(), request, arrived);
            continue;
        }
        // Only these say them, and the agent reads them once.
        let about = match matches!(method, Some("initialize" | "server/discover")) {
            true => introduction(lock(&shared.places).tell().as_ref()),
            false => String::new(),
        };
        let unasked = Permission::Unasked;
        let reply = protocol::answer(&request, unasked, &about, &commands, &mut context);
        if method == Some("initialize") {
            let answer: Value = serde_json::from_str(&reply.body).unwrap_or_default();
            let version = answer["result"]["protocolVersion"].as_str();
            agreed = version.map(String::from).or(agreed);
        }
        if !reply.body.is_empty() {
            shared.write(&reply.body);
        }
    }
    Ok(())
}

fn is_id(id: &Value) -> bool {
    id.is_string() || id.is_i64() || id.is_u64()
}

/// How the agent calls itself, in the handshake or, since there is none, in every message.
fn name_of(params: &Value) -> Option<String> {
    let client = match &params["clientInfo"] {
        Value::Null => &params["_meta"]["io.modelcontextprotocol/clientInfo"],
        client => client,
    };
    let name = client["title"].as_str().or(client["name"].as_str())?;
    Some(name.chars().take(100).collect())
}

fn introduction(project: Option<&Found>) -> String {
    let start = match project {
        Some(Found {
            project, in_window, ..
        }) => format!(
            "You work on the project in {}{}.",
            project.display(),
            match in_window {
                true => ", which is open in the window of the Isotope Editor",
                false => ", without a window of the Isotope Editor",
            }
        ),
        None => "It is not clear yet which project you work on: call choose-project first, and \
                 read PROJECT below as the folder that it returns."
            .into(),
    };
    let folder = project.map_or("PROJECT", |project| &project.folder);
    format!(
        "{start} The person can open another one, and you are told before a command runs there. \
         {}",
        instructions(folder)
    )
}

impl Shared {
    /// Nobody is left to tell if that fails.
    fn write(&self, message: &str) {
        let _ = stdio::write(&mut *lock(&self.output), message);
    }

    fn cancel(&self, id: &Value) {
        if let Some(call) = lock(&self.calls).get_mut(&id.to_string()) {
            call.is_cancelled = true;
            if let Some(canceller) = &call.canceller {
                canceller.cancel();
            }
        }
    }

    /// Answers on a thread of its own, so that the agent can cancel it.
    fn start(&self, id: Value, request: Request, arrived: Instant) {
        let refuse = |why| self.write(&protocol::failed(&request, &id, &Error::failed(why)));
        let key = id.to_string();
        let mut calls = lock(&self.calls);
        if calls.len() >= MAX_CALLS || calls.contains_key(&key) {
            drop(calls);
            return refuse("too many calls at once. Wait for the answers to the others");
        }
        calls.insert(key.clone(), Call::default());
        drop(calls);
        let shared = self.clone();
        let request = Arc::new(request);
        let (own_id, own_request) = (id.clone(), request.clone());
        let work = move || {
            let answer = shared.answer(&own_id, &own_request, arrived);
            let call = lock(&shared.calls).remove(&own_id.to_string());
            // The agent no longer knows a call that it cancelled.
            if !call.is_some_and(|call| call.is_cancelled) {
                shared.write(&answer);
            }
        };
        if let Err(error) = thread::Builder::new().name("call".into()).spawn(work) {
            lock(&self.calls).remove(&key);
            self.write(&protocol::failed(&request, &id, &Error::failed(error)));
        }
    }

    fn answer(&self, id: &Value, request: &Request, arrived: Instant) -> String {
        let failed = |error: Error| protocol::failed(request, id, &error);
        let mut note = None;
        for i in 0..TRIES {
            if i > 0 {
                // A window is closing or starting.
                thread::sleep(Duration::from_millis(250));
            }
            let place = match lock(&self.places).next(arrived) {
                Ok(place) => place,
                Err(error) => return failed(error),
            };
            note = place.note.or(note);
            match self.call(id, request, &place.address) {
                Ok(mut answer) => {
                    answer["id"] = id.clone();
                    // Errors of the protocol have no result, and must not get one.
                    let content = answer.pointer_mut("/result/content");
                    if let (Some(note), Some(content)) =
                        (note, content.and_then(Value::as_array_mut))
                    {
                        content.push(json!({ "type": "text", "text": note }));
                    }
                    return answer.to_string();
                }
                Err(CallError::NotReached) => lock(&self.places).forget(&place.address),
                Err(CallError::Cancelled) => return String::new(),
                Err(CallError::Lost) => {
                    return failed(Error::Failed {
                        message: "the editor was closed before it answered, so the command may \
                                  have done its work or not"
                            .into(),
                        file: None,
                        line: None,
                        fix: Some("look at what changed before you call it again".into()),
                    });
                }
                Err(CallError::TooLong) => {
                    return failed(Error::failed(
                        "the command takes too long, and may still finish",
                    ));
                }
            }
        }
        failed(Error::failed(
            "the editor can't be reached, so nothing ran. Call it again in a moment",
        ))
    }

    fn call(&self, id: &Value, request: &Request, address: &Address) -> Result<Value, CallError> {
        // While it waited for a window, for example.
        if lock(&self.calls)
            .get(&id.to_string())
            .is_some_and(|call| call.is_cancelled)
        {
            return Err(CallError::Cancelled);
        }
        let sent = client::send(address, request)?;
        if let Some(call) = lock(&self.calls).get_mut(&id.to_string()) {
            if call.is_cancelled {
                return Err(CallError::Cancelled);
            }
            call.canceller = Some(sent.canceller());
        }
        sent.answer()
    }
}

/// Lets the window show that the agent is there. Ends with what sends the names.
fn attend(places: &Mutex<Places>, names: &Receiver<String>) {
    let mut name = None;
    let mut there: Option<(Address, Attendance)> = None;
    loop {
        match names.recv_timeout(LOOK) {
            Ok(new) if name.as_ref() != Some(&new) => {
                name = Some(new);
                there = None;
            }
            // An agent can say it with every call, so there may never be a pause.
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some(name) = &name else { continue };
        let window = lock(places).window();
        there.take_if(|(address, there)| Some(&*address) != window.as_ref() || there.is_over());
        if there.is_none()
            && let Some(address) = window
            // It tries again soon.
            && let Ok(attendance) = client::attend(&address, name)
        {
            there = Some((address, attendance));
        }
    }
}

const CHOOSE: &str = "choose-project";

#[derive(Deserialize, JsonSchema)]
struct ChooseProject {
    /// The path of one of `projects`. Leave it out to see which there are.
    project: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Chosen {
    /// The one that you work on now. Nothing if that is not clear.
    now: Option<Found>,
    /// Why it is not clear, and what to do.
    problem: Option<String>,
    /// All that you can choose from.
    projects: Vec<Found>,
}

fn choose_project() -> Command {
    Command::read_only(
        CHOOSE,
        "Says which project you work on, and which others there are. With project, you work on \
         that one from then on, also if the person opens another. Call it if the person means \
         another project, or if an error says that the project is not clear.",
        |context: &Context, input: ChooseProject| {
            let places = context.get::<Arc<Mutex<Places>>>()?;
            let mut places = lock(places);
            let (now, problem) = match places.choose(input.project.as_deref()) {
                Ok(now) => (Some(now), None),
                Err(error) if input.project.is_some() => return Err(error),
                Err(error) => (None, Some(error.to_string())),
            };
            Ok(Chosen {
                now,
                problem,
                projects: places.all(),
            })
        },
    )
}
