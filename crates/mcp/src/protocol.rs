// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The messages of MCP. Since version 2026-07-28 every request says all there
//! is to know about it. Older clients start with a handshake, but need no
//! memory of it here, because they repeat the version in each request.

use std::panic::{AssertUnwindSafe, catch_unwind};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use commands::{Call, CommandInfo, Commands, Context, Effect, Error, Picture, Pictures};
use serde_json::{Map, Value, json};

use crate::http::Request;
use crate::question::{Permission, Wanted, lines};

const CURRENT: &str = "2026-07-28";
/// With a handshake. The newest comes first.
const OLDER: [&str; 2] = ["2025-11-25", "2025-06-18"];
/// How long a client may keep the list of tools, in milliseconds.
const KEEP: u64 = 60_000;
/// Far more than any real name needs, and far less than `http` reads.
const MAX_HEADER: usize = 1024;

const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const HEADER_MISMATCH: i64 = -32020;
const UNSUPPORTED_VERSION: i64 = -32022;

pub struct Reply {
    pub status: u16,
    /// Empty for a notification.
    pub body: String,
    /// The command panicked, so the commands and their context may be half changed.
    pub crashed: bool,
    /// The command did not run, because the person must be asked first. The body is
    /// for when that is not possible.
    pub wanted: Option<Wanted>,
    /// The call that the agent does not want any more.
    pub cancelled: Option<Value>,
}

/// An error of the protocol. What goes wrong in a command is a result instead,
/// because clients show only those to their model.
struct Failure {
    status: u16,
    code: i64,
    message: String,
    data: Option<Value>,
}

fn failure(status: u16, code: i64, message: impl Into<String>) -> Failure {
    Failure {
        status,
        code,
        message: message.into(),
        data: None,
    }
}

pub fn error(id: Option<Value>, code: i64, message: &str, data: Option<Value>) -> String {
    let mut body = json!({ "jsonrpc": "2.0", "error": { "code": code, "message": message } });
    if let Some(id) = id {
        body["id"] = id;
    }
    if let Some(data) = data {
        body["error"]["data"] = data;
    }
    body.to_string()
}

/// The answer to a call that can't run here, so that the model gets to know why.
pub fn failed(request: &Request, id: &Value, error: &Error) -> String {
    let mut result = failed_result(&error.to_json());
    if request.version.as_deref() == Some(CURRENT) {
        add_current(&mut result);
    }
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

/// What every result of the current version has.
fn add_current(result: &mut Value) {
    result["resultType"] = "complete".into();
    result["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": server_info() });
}

fn failed_result(error: &Value) -> Value {
    json!({ "content": [{ "type": "text", "text": error.to_string() }], "isError": true })
}

/// Runs what the request asks for. `instructions` tell a model how to use the
/// commands here. `permission` is what the person said about this very request.
pub fn answer(
    request: &Request,
    permission: Permission,
    instructions: &str,
    commands: &Commands,
    context: &mut Context,
) -> Reply {
    let (mut id, mut cancelled) = (None, None);
    let mut state = State {
        commands,
        context,
        permission,
        crashed: false,
        wanted: None,
    };
    let result = read(request, &mut id).and_then(|message| match message {
        Message::Notification { cancels } => {
            cancelled = cancels;
            Ok(None)
        }
        Message::Asked(asked) => asked.answer(instructions, &mut state).map(Some),
    });
    let State {
        crashed, wanted, ..
    } = state;
    let wanted = wanted.map(|wanted| Wanted {
        id: id.clone().unwrap_or_default(),
        ..wanted
    });
    let (status, body) = match result {
        Ok(None) => (202, String::new()),
        Ok(Some(result)) => (
            200,
            json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
        ),
        Err(failure) => (
            failure.status,
            error(id, failure.code, &failure.message, failure.data),
        ),
    };
    Reply {
        status,
        body,
        crashed,
        wanted,
        cancelled,
    }
}

/// What a call works on, and what else comes out of it.
struct State<'a> {
    commands: &'a Commands,
    context: &'a mut Context,
    permission: Permission,
    crashed: bool,
    wanted: Option<Wanted>,
}

enum Message {
    Notification {
        /// The id of a call that is no longer wanted.
        cancels: Option<Value>,
    },
    Asked(Asked),
}

struct Asked {
    method: String,
    params: Map<String, Value>,
    /// The client speaks the current version, not one with a handshake.
    current: bool,
}

fn read(request: &Request, id: &mut Option<Value>) -> Result<Message, Failure> {
    let invalid = |message| failure(400, INVALID_REQUEST, message);
    let message: Value = serde_json::from_slice(&request.body)
        .map_err(|error| failure(400, PARSE_ERROR, format!("the body is not JSON: {error}")))?;
    let Value::Object(mut message) = message else {
        return Err(invalid("the body must be one JSON object"));
    };
    let given_id = message.remove("id");
    if given_id
        .as_ref()
        .is_some_and(|id| !id.is_string() && !id.is_i64() && !id.is_u64())
    {
        return Err(invalid("the id must be text or a whole number"));
    }
    *id = given_id;
    if message.get("jsonrpc") != Some(&json!("2.0")) {
        return Err(invalid("jsonrpc must be \"2.0\""));
    }
    let Some(Value::String(method)) = message.remove("method") else {
        return Err(invalid("the message has no method"));
    };
    let mut params = match message.remove("params") {
        None => Map::new(),
        Some(Value::Object(params)) => params,
        Some(_) => return Err(invalid("params must be an object")),
    };
    if id.is_none() {
        let cancels = (method == "notifications/cancelled").then(|| params.remove("requestId"));
        return Ok(Message::Notification {
            cancels: cancels.flatten(),
        });
    }
    let current = check_version(request, &method, &params)?;
    Ok(Message::Asked(Asked {
        method,
        params,
        current,
    }))
}

/// Whether it is the current version. That one repeats parts of the message in
/// headers, which must agree with it.
fn check_version(
    request: &Request,
    method: &str,
    params: &Map<String, Value>,
) -> Result<bool, Failure> {
    let mismatch = |message| failure(400, HEADER_MISMATCH, message);
    let meta = |name: &str| {
        let meta = params.get("_meta")?;
        meta.get(format!("io.modelcontextprotocol/{name}"))
    };
    let declared = meta("protocolVersion").map(|version| version.as_str().unwrap_or_default());
    if method == "initialize" && declared.is_none() {
        return Ok(false);
    }
    let Some(version) = request.version.as_deref() else {
        return Err(mismatch(
            "the version of the protocol is missing. Start with initialize, or repeat the version \
             in each request: in _meta and, over HTTP, in the header MCP-Protocol-Version",
        ));
    };
    if declared.is_some_and(|declared| declared != version) {
        return Err(mismatch(
            "the header MCP-Protocol-Version differs from _meta",
        ));
    }
    if OLDER.contains(&version) {
        return Ok(false);
    }
    if version != CURRENT {
        let requested: String = version.chars().take(60).collect();
        return Err(Failure {
            data: Some(json!({ "supported": versions(), "requested": requested })),
            ..failure(400, UNSUPPORTED_VERSION, "Unsupported protocol version")
        });
    }
    if declared.is_none() || !meta("clientCapabilities").is_some_and(Value::is_object) {
        let message = "_meta must have io.modelcontextprotocol/protocolVersion and \
            io.modelcontextprotocol/clientCapabilities";
        return Err(failure(400, INVALID_PARAMS, message));
    }
    if request.method.as_deref() != Some(method) {
        return Err(mismatch(
            "the header Mcp-Method is missing or differs from the body",
        ));
    }
    if method == "tools/call" {
        let name = request.name.as_deref().and_then(decode);
        if name.as_deref() != params.get("name").and_then(Value::as_str) || name.is_none() {
            return Err(mismatch(
                "the header Mcp-Name is missing or differs from the body",
            ));
        }
    }
    Ok(true)
}

/// Clients encode names that don't fit in a header.
fn decode(header: &str) -> Option<String> {
    let encoded = header.strip_prefix("=?base64?");
    match encoded.and_then(|rest| rest.strip_suffix("?=")) {
        None => Some(header.into()),
        Some(encoded) => String::from_utf8(BASE64_STANDARD.decode(encoded).ok()?).ok(),
    }
}

/// Whether clients can send it in a header as it is.
pub(crate) fn fits_in_header(text: &str) -> bool {
    text.len() <= MAX_HEADER && text.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The opposite of `decode`. `None` if the name is too long.
pub(crate) fn encode(name: &str) -> Option<String> {
    if fits_in_header(name) && !name.starts_with("=?base64?") {
        return Some(name.into());
    }
    (name.len() <= MAX_HEADER).then(|| format!("=?base64?{}?=", BASE64_STANDARD.encode(name)))
}

fn versions() -> Vec<&'static str> {
    [CURRENT].into_iter().chain(OLDER).collect()
}

fn server_info() -> Value {
    json!({ "name": "isotope-editor", "version": env!("CARGO_PKG_VERSION") })
}

impl Asked {
    fn answer(self, instructions: &str, state: &mut State) -> Result<Value, Failure> {
        let capabilities = json!({ "tools": {} });
        let (mut result, keep) = match (self.method.as_str(), self.current) {
            ("server/discover", true) => {
                let result = json!({
                    "supportedVersions": versions(),
                    "capabilities": capabilities,
                    "instructions": instructions,
                });
                (result, true)
            }
            ("initialize", false) => {
                let wanted = self.params.get("protocolVersion").and_then(Value::as_str);
                let known = OLDER.into_iter().find(|v| Some(*v) == wanted);
                let result = json!({
                    "protocolVersion": known.unwrap_or(OLDER[0]),
                    "capabilities": capabilities,
                    "serverInfo": server_info(),
                    "instructions": instructions,
                });
                (result, false)
            }
            ("ping", false) => (json!({}), false),
            ("tools/list", _) => {
                if self.params.contains_key("cursor") {
                    return Err(failure(200, INVALID_PARAMS, "the list has only one page"));
                }
                let tools: Vec<_> = state.commands.list().map(tool).collect();
                (json!({ "tools": tools }), true)
            }
            ("tools/call", _) => (call(self.params, state)?, false),
            (_, current) => {
                // Older clients take 404 for a server that is gone.
                let status = if current { 404 } else { 200 };
                return Err(failure(status, METHOD_NOT_FOUND, "Method not found"));
            }
        };
        if self.current {
            add_current(&mut result);
            if keep {
                result["ttlMs"] = KEEP.into();
                result["cacheScope"] = "private".into();
            }
        }
        Ok(result)
    }
}

fn tool(command: &CommandInfo) -> Value {
    let mut description = command.description.clone();
    if command.effect == Effect::NeedsConfirmation {
        description += " The user is asked first, and can refuse.";
    }
    let mut tool = json!({
        "name": command.name,
        "description": description,
        "inputSchema": brief(&command.input_schema, false),
        "annotations": {
            "readOnlyHint": command.effect == Effect::ReadOnly,
            "destructiveHint": command.effect == Effect::NeedsConfirmation,
            "openWorldHint": false,
        },
    });
    if is_object(&command.result_schema) {
        tool["outputSchema"] = brief(&command.result_schema, true);
    }
    tool
}

/// The schema without what a model doesn't need, because agents read those of all commands
/// at the start. The limits of an input stay, as errors would only say them later.
fn brief(schema: &Value, is_result: bool) -> Value {
    let Value::Object(schema) = schema else {
        return schema.clone();
    };
    let is_needed = |(name, value): &(&String, &Value)| match name.as_str() {
        "format" => false,
        "default" => !value.is_null(),
        "additionalProperties" => !is_result || value.is_object(),
        "minimum" | "maximum" | "minItems" | "maxItems" => !is_result,
        _ => true,
    };
    let of_all = |parts: &Value| match parts {
        Value::Array(parts) => parts.iter().map(|part| brief(part, is_result)).collect(),
        Value::Object(parts) => {
            let parts = parts.iter();
            let parts = parts.map(|(name, part)| (name.clone(), brief(part, is_result)));
            Value::Object(parts.collect())
        }
        other => other.clone(),
    };
    let new = schema.iter().filter(is_needed).map(|(name, value)| {
        let value = match name.as_str() {
            "items" | "additionalProperties" => brief(value, is_result),
            "properties" | "oneOf" | "anyOf" => of_all(value),
            // Its lines are only those of the source.
            "description" => match value.as_str() {
                Some(text) => text.replace('\n', " ").into(),
                None => value.clone(),
            },
            _ => value.clone(),
        };
        (name.clone(), value)
    });
    Value::Object(new.collect())
}

/// Older versions allow no other structured results.
fn is_object(schema: &Value) -> bool {
    schema["type"] == "object"
}

fn call(mut params: Map<String, Value>, state: &mut State) -> Result<Value, Failure> {
    let State {
        commands,
        context,
        permission,
        crashed,
        wanted,
    } = state;
    let invalid = |message: String| failure(200, INVALID_PARAMS, message);
    let Some(Value::String(name)) = params.remove("name") else {
        return Err(invalid("the call has no name".into()));
    };
    let input = params
        .remove("arguments")
        .unwrap_or_else(|| Value::Object(Map::new()));
    context.insert(Pictures::default());
    let info = commands.list().find(|info| info.name == name);
    // Some commands only find out while they run that someone has to confirm them.
    let can_be_risky = info.is_some_and(|info| info.effect != Effect::ReadOnly);
    let mut shown = if can_be_risky {
        lines(&input)
    } else {
        Vec::new()
    };
    // Nothing in a request can confirm a call, because the agent writes all of it.
    let call = Call {
        command: &name,
        input,
        confirmed: *permission == Permission::Allowed,
    };
    let text = |text: String| json!({ "type": "text", "text": text });
    // The caller of `answer` gets rid of what a crash leaves half done.
    let Ok(result) = catch_unwind(AssertUnwindSafe(|| commands.run(context, call))) else {
        *crashed = true;
        let told = match diagnostics::crash_report() {
            Some(path) => format!("The crash report {}", path.display()),
            None => "Standard error of the program".into(),
        };
        return Ok(failed_result(&json!({
            "error": "crashed",
            "message": "the command crashed, which is a mistake in Isotope. It may have done \
                part of its work. Commands still work",
            "fix": format!("look at what it changed before you try again. {told} says what happened"),
        })));
    };
    let result = match result {
        Ok(result) => result,
        Err(error @ Error::UnknownCommand { .. }) => return Err(invalid(error.to_string())),
        Err(error) => {
            let mut value = error.to_json();
            if let Error::NeedsConfirmation { command, reason } = error {
                let (message, fix) = why_not(*permission);
                value["message"] = format!("{command} did not run: {message}").into();
                value["fix"] = fix.into();
                if *permission == Permission::Refused {
                    value["error"] = "refused".into();
                }
                if *permission == Permission::Unasked {
                    // It can contain names that the agent chose, as the input does.
                    if let Some(reason) = &reason {
                        shown.splice(..0, lines(&json!({ "reason": reason })));
                    }
                    *wanted = info.map(|info| Wanted {
                        command,
                        description: info.description.clone(),
                        input: shown,
                        reason,
                        id: Value::Null,
                    });
                }
            }
            return Ok(failed_result(&value));
        }
    };
    let mut content = vec![text(result.to_string())];
    let pictures = context.insert(Pictures::default()).unwrap_or_default();
    // Images have no field for a name.
    content.extend(
        pictures
            .into_vec()
            .into_iter()
            .flat_map(|Picture { name, png }| {
                let data = BASE64_STANDARD.encode(png);
                let image = json!({ "type": "image", "data": data, "mimeType": "image/png" });
                [text(name), image]
            }),
    );
    let mut answer = json!({ "content": content, "isError": false });
    if info.is_some_and(|info| is_object(&info.result_schema)) {
        answer["structuredContent"] = result;
    }
    Ok(answer)
}

/// Why a command that needs a confirmation did not run, and what the agent can do.
fn why_not(permission: Permission) -> (&'static str, &'static str) {
    match permission {
        Permission::Unasked | Permission::Allowed | Permission::Nobody => (
            "it needs the user's permission, and there is nobody to ask",
            "tell the user what you want to do and why, and let them do it themselves",
        ),
        Permission::Refused => (
            "the user refused it",
            "don't try it again. Ask the user what they want instead",
        ),
        Permission::Late => (
            "it needs the user's permission, and nobody answered in time",
            "tell the user what you want to do and why, and that the Isotope Editor will ask \
             them. Call it again when they are ready",
        ),
        Permission::Cancelled => (
            "the call was cancelled",
            "call it again if you still want it",
        ),
        Permission::Busy => (
            "it needs the user's permission, and they are still being asked about another command",
            "wait for the answer to that one, then call it again",
        ),
        Permission::TooSoon => (
            "it needs the user's permission, and they did not allow the last command, just now",
            "ask the user what they want before you call it again",
        ),
    }
}
