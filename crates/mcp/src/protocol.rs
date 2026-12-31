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

const CURRENT: &str = "2026-07-28";
/// With a handshake. The newest comes first.
const OLDER: [&str; 2] = ["2025-11-25", "2025-06-18"];
/// How long a client may keep the list of tools, in milliseconds.
const KEEP: u64 = 60_000;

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

/// Runs what the request asks for. `instructions` tell a model how to use the
/// commands here.
pub fn answer(
    request: &Request,
    instructions: &str,
    commands: &Commands,
    context: &mut Context,
) -> Reply {
    let (mut id, mut crashed) = (None, false);
    let result = read(request, &mut id).and_then(|asked| match asked {
        None => Ok(None),
        Some(asked) => asked
            .answer(instructions, commands, context, &mut crashed)
            .map(Some),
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
    }
}

struct Asked {
    method: String,
    params: Map<String, Value>,
    /// The client speaks the current version, not one with a handshake.
    current: bool,
}

/// `None` is a notification. There is none to act on.
fn read(request: &Request, id: &mut Option<Value>) -> Result<Option<Asked>, Failure> {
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
    let params = match message.remove("params") {
        None => Map::new(),
        Some(Value::Object(params)) => params,
        Some(_) => return Err(invalid("params must be an object")),
    };
    if id.is_none() {
        return Ok(None);
    }
    let current = check_version(request, &method, &params)?;
    Ok(Some(Asked {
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
        return Err(mismatch("the header MCP-Protocol-Version is missing"));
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

fn versions() -> Vec<&'static str> {
    [CURRENT].into_iter().chain(OLDER).collect()
}

fn server_info() -> Value {
    json!({ "name": "isotope-editor", "version": env!("CARGO_PKG_VERSION") })
}

impl Asked {
    fn answer(
        self,
        instructions: &str,
        commands: &Commands,
        context: &mut Context,
        crashed: &mut bool,
    ) -> Result<Value, Failure> {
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
                let tools: Vec<_> = commands.list().map(tool).collect();
                (json!({ "tools": tools }), true)
            }
            ("tools/call", _) => (call(self.params, commands, context, crashed)?, false),
            (_, current) => {
                // Older clients take 404 for a server that is gone.
                let status = if current { 404 } else { 200 };
                return Err(failure(status, METHOD_NOT_FOUND, "Method not found"));
            }
        };
        if self.current {
            result["resultType"] = "complete".into();
            result["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": server_info() });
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
        description += " Always refused here, because the user can't confirm it.";
    }
    let mut tool = json!({
        "name": command.name,
        "description": description,
        "inputSchema": command.input_schema,
        "annotations": {
            "readOnlyHint": command.effect == Effect::ReadOnly,
            "destructiveHint": command.effect == Effect::NeedsConfirmation,
            "openWorldHint": false,
        },
    });
    if is_object(&command.result_schema) {
        tool["outputSchema"] = command.result_schema.clone();
    }
    tool
}

/// Older versions allow no other structured results.
fn is_object(schema: &Value) -> bool {
    schema["type"] == "object"
}

fn call(
    mut params: Map<String, Value>,
    commands: &Commands,
    context: &mut Context,
    crashed: &mut bool,
) -> Result<Value, Failure> {
    let invalid = |message: String| failure(200, INVALID_PARAMS, message);
    let Some(Value::String(name)) = params.remove("name") else {
        return Err(invalid("the call has no name".into()));
    };
    let input = params
        .remove("arguments")
        .unwrap_or_else(|| Value::Object(Map::new()));
    context.insert(Pictures::default());
    // Nothing in a request can confirm a call, because the agent writes all of it.
    let call = Call {
        command: &name,
        input,
        confirmed: false,
    };
    let text = |text: String| json!({ "type": "text", "text": text });
    let failed = |error: Value| json!({ "content": [text(error.to_string())], "isError": true });
    // The caller of `answer` gets rid of what a crash leaves half done.
    let Ok(result) = catch_unwind(AssertUnwindSafe(|| commands.run(context, call))) else {
        *crashed = true;
        return Ok(failed(json!({
            "error": "crashed",
            "message": "the command crashed, which is a mistake in Isotope. It may have done \
                part of its work. Commands still work",
            "fix": "look at what it changed before you try again. The newest crash report in \
                the folder logs says what happened",
        })));
    };
    let result = match result {
        Ok(result) => result,
        Err(error @ Error::UnknownCommand { .. }) => return Err(invalid(error.to_string())),
        Err(error) => {
            let mut value = error.to_json();
            if let Error::NeedsConfirmation { .. } = error {
                value["fix"] = "this connection can't ask the user. Tell them what you want to \
                    do and why, and let them do it themselves"
                    .into();
            }
            return Ok(failed(value));
        }
    };
    let mut content = vec![text(result.to_string())];
    let pictures = context.insert(Pictures::default()).unwrap_or_default();
    // Images have no field for a name.
    content.extend(pictures.0.into_iter().flat_map(|Picture { name, png }| {
        let data = BASE64_STANDARD.encode(png);
        let image = json!({ "type": "image", "data": data, "mimeType": "image/png" });
        [text(name), image]
    }));
    let mut answer = json!({ "content": content, "isError": false });
    let mut list = commands.list();
    if list.any(|info| info.name == name && is_object(&info.result_schema)) {
        answer["structuredContent"] = result;
    }
    Ok(answer)
}
