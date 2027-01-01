// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Messages over standard input and output: each is one line of JSON.

use std::io::{self, BufRead, Read, Write};

use serde_json::Value;

use crate::http::{MAX_BODY, Request};
use crate::protocol::{encode, fits_in_header};

#[derive(Debug, PartialEq)]
pub enum Line {
    Message(Vec<u8>),
    /// Longer than `http::MAX_BODY`. All of it was skipped.
    TooLong,
}

/// `None` at the end of the input. Skips empty lines.
pub fn read(input: &mut impl BufRead) -> io::Result<Option<Line>> {
    loop {
        let mut line = Vec::new();
        // With room for the end of the longest line.
        let most = MAX_BODY as u64 + 2;
        if Read::take(&mut *input, most).read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        let has_end = line.ends_with(b"\n");
        if has_end {
            line.pop();
            line.pop_if(|last| *last == b'\r');
        }
        if line.len() > MAX_BODY {
            if !has_end {
                input.skip_until(b'\n')?;
            }
            return Ok(Some(Line::TooLong));
        }
        if !line.trim_ascii().is_empty() {
            return Ok(Some(Line::Message(line)));
        }
    }
}

/// Gives a message what clients send over HTTP as headers. `agreed` is the version from the
/// handshake, if there was one.
///
/// What is missing or can't be in a header is left out, and `protocol::answer` explains it.
pub fn to_request(message: Vec<u8>, agreed: Option<&str>) -> Request {
    let json: Value = serde_json::from_slice(&message).unwrap_or_default();
    let header = |value: &Value| {
        let text = value.as_str().filter(|text| fits_in_header(text));
        text.map(String::from)
    };
    let params = &json["params"];
    let version = header(&params["_meta"]["io.modelcontextprotocol/protocolVersion"]);
    let name = match json["method"] == "tools/call" {
        true => params["name"].as_str().and_then(encode),
        false => None,
    };
    Request {
        version: version.or_else(|| agreed.map(String::from)),
        method: header(&json["method"]),
        name,
        body: message,
    }
}

/// Writes one line at once, so that the other side never waits for the rest of it.
pub fn write(output: &mut (impl Write + ?Sized), message: &str) -> io::Result<()> {
    // JSON can only have them between its parts, where a space means the same.
    let mut line = message.replace(['\n', '\r'], " ");
    line.push('\n');
    output.write_all(line.as_bytes())?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use std::io::BufReader;

    use commands::{Command, Commands, Context};
    use serde_json::json;

    use super::*;
    use crate::protocol::{self, Reply};
    use crate::question::Permission;

    const CURRENT: &str = "2026-07-28";
    const OLDER: [&str; 2] = ["2025-11-25", "2025-06-18"];

    #[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
    struct Text {
        /// Any text.
        text: String,
    }

    fn message(text: &str) -> Option<Line> {
        Some(Line::Message(text.into()))
    }

    /// Takes the message on the way that it has in the helper.
    fn answer(message: &Value, agreed: Option<&str>) -> Reply {
        let mut line = Vec::new();
        write(&mut line, &message.to_string()).unwrap();
        let Some(Line::Message(message)) = read(&mut &line[..]).unwrap() else {
            panic!("the message is lost");
        };
        answer_to(message, agreed)
    }

    fn answer_to(message: Vec<u8>, agreed: Option<&str>) -> Reply {
        let mut commands = Commands::default();
        let echo = |_: &Context, input: Text| Ok(input);
        let echo = Command::read_only("echo", "Returns its input.", echo);
        commands.register(echo).unwrap();
        let request = to_request(message, agreed);
        let context = &mut Context::default();
        protocol::answer(&request, Permission::Unasked, "Hi.", &commands, context)
    }

    fn body(reply: &Reply) -> Value {
        serde_json::from_str(&reply.body).unwrap()
    }

    fn request(method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": "a", "method": method, "params": params })
    }

    fn with_version(mut params: Value, version: &str) -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": version,
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        params
    }

    fn result(message: &Value, agreed: Option<&str>) -> Value {
        let mut body = body(&answer(message, agreed));
        assert_eq!(body["id"], "a", "{body}");
        assert!(body["result"].is_object(), "{body}");
        body["result"].take()
    }

    fn error(message: &Value, agreed: Option<&str>) -> Value {
        let mut body = body(&answer(message, agreed));
        assert_eq!(body["id"], "a", "{body}");
        body["error"].take()
    }

    fn has_echo(tools: &Value) -> bool {
        let mut tools = tools["tools"].as_array().unwrap().iter();
        tools.any(|tool| tool["name"] == "echo")
    }

    #[test]
    fn every_line_is_a_message() {
        let text = "\n{1}\n\r\n  \n{\r2}\r\n\n{3}";
        // Also when it arrives in tiny parts.
        for size in [1, 4, 100] {
            let input = &mut BufReader::with_capacity(size, text.as_bytes());
            assert_eq!(read(input).unwrap(), message("{1}"));
            assert_eq!(read(input).unwrap(), message("{\r2}"));
            assert_eq!(read(input).unwrap(), message("{3}"));
            assert_eq!(read(input).unwrap(), None);
            assert_eq!(read(input).unwrap(), None);
        }
    }

    #[test]
    fn a_line_that_is_too_long_is_skipped() {
        for end in ["\n", "\r\n"] {
            let longest = "x".repeat(MAX_BODY);
            let mut text = format!("{longest}{end}");
            for more in [1, 2, 3, MAX_BODY] {
                text += &format!("{longest}{}{end}", "y".repeat(more));
            }
            text += &format!("next{end}{longest}y");
            let input = &mut text.as_bytes();
            assert!(read(input).unwrap() == message(&longest));
            for _ in 0..4 {
                assert!(read(input).unwrap() == Some(Line::TooLong));
            }
            assert!(read(input).unwrap() == message("next"));
            assert!(read(input).unwrap() == Some(Line::TooLong));
            assert!(read(input).unwrap().is_none());
        }
    }

    #[test]
    fn a_message_is_written_as_one_line() {
        let mut output = Vec::new();
        write(&mut output, "{\r\n\"a\": \"\\n\"\n}").unwrap();
        write(&mut output, "{}").unwrap();
        assert_eq!(output, b"{  \"a\": \"\\n\" }\n{}\n");
    }

    #[test]
    fn headers_come_from_the_message() {
        let headers = |message: &Value, agreed| {
            let request = to_request(message.to_string().into(), agreed);
            (request.version, request.method, request.name)
        };
        let text = |text: &str| Some(text.to_string());
        let call = |name: &str| request("tools/call", json!({ "name": name }));
        let list = request("tools/list", with_version(json!({ "name": "x" }), CURRENT));
        let found = headers(&list, Some(OLDER[0]));
        assert_eq!(found, (text(CURRENT), text("tools/list"), None));
        let found = headers(&call("echo"), Some(OLDER[1]));
        assert_eq!(found, (text(OLDER[1]), text("tools/call"), text("echo")));
        let found = headers(&call("a b"), None);
        assert_eq!(found.2, text("=?base64?YSBi?="));
        assert_eq!(found.0, None);

        // None of it can become a header of its own, or too long for one.
        for bad in ["a\r\nHost: b", "é", &"x".repeat(2000)] {
            let found = headers(&request(bad, with_version(json!({}), bad)), None);
            assert_eq!(found, (None, None, None));
        }
        assert_eq!(headers(&call(&"x".repeat(2000)), None).2, None);
        for odd in [json!([1]), json!("a"), json!({ "method": 1, "params": [] })] {
            assert_eq!(headers(&odd, None), (None, None, None));
        }
    }

    #[test]
    fn the_current_version_needs_no_handshake() {
        // A client may change its mind after a handshake.
        for agreed in [None, Some(OLDER[0])] {
            let ask = |method: &str, params| {
                let params = with_version(params, CURRENT);
                result(&request(method, params), agreed)
            };
            let about = ask("server/discover", json!({}));
            assert_eq!(about["supportedVersions"][0], CURRENT);
            assert_eq!(about["instructions"], "Hi.");
            let tools = ask("tools/list", json!({}));
            assert!(has_echo(&tools), "{tools}");
            let params = json!({ "name": "echo", "arguments": { "text": "a\nb" } });
            let done = ask("tools/call", params);
            assert_eq!(done["structuredContent"]["text"], "a\nb");
            assert_eq!(done["resultType"], "complete");
        }
        // It has no ping.
        let ping = request("ping", with_version(json!({}), CURRENT));
        assert_eq!(error(&ping, None)["code"], -32601);
    }

    #[test]
    fn older_versions_start_with_a_handshake() {
        for version in OLDER {
            let hello = request("initialize", json!({ "protocolVersion": version }));
            let agreed = result(&hello, None)["protocolVersion"].take();
            assert_eq!(agreed, version);
            let ask = |method: &str, params| result(&request(method, params), agreed.as_str());
            assert_eq!(ask("ping", json!({})), json!({}));
            let tools = ask("tools/list", json!({}));
            assert!(has_echo(&tools), "{tools}");
            let params = json!({ "name": "echo", "arguments": { "text": "hi" } });
            let done = ask("tools/call", params);
            assert_eq!(done["structuredContent"]["text"], "hi");
            let discover = request("server/discover", json!({}));
            assert_eq!(error(&discover, agreed.as_str())["code"], -32601);
        }
    }

    #[test]
    fn notifications_get_no_answer() {
        for agreed in [None, Some(OLDER[0])] {
            let started = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
            let reply = answer(&started, agreed);
            assert_eq!((reply.status, &*reply.body), (202, ""));
            assert_eq!(reply.cancelled, None);
            let params = json!({ "requestId": "a" });
            let cancelled = json!({
                "jsonrpc": "2.0", "method": "notifications/cancelled", "params": params,
            });
            let reply = answer(&cancelled, agreed);
            assert_eq!((reply.status, &*reply.body), (202, ""));
            assert_eq!(reply.cancelled, Some(json!("a")));
        }
    }

    #[test]
    fn mistakes_are_explained_with_the_id() {
        let list = request("tools/list", json!({}));
        let missing = error(&list, None);
        assert_eq!(missing["code"], -32020);
        let message = missing["message"].as_str().unwrap();
        assert!(message.contains("initialize"), "{message}");

        let unknown = request("tools/list", with_version(json!({}), "1900-01-01"));
        let unknown = error(&unknown, None);
        assert_eq!(unknown["code"], -32022);
        assert_eq!(unknown["data"]["supported"][0], CURRENT);

        // The header of the name agrees with it, whatever it is.
        for name in ["other", "écho", "a\nb", "", "=?base64?ZWNobw==?="] {
            let params = with_version(json!({ "name": name }), CURRENT);
            let found = error(&request("tools/call", params), None);
            assert_eq!(found["code"], -32602, "{name}: {found}");
        }
        let long = json!({ "name": "x".repeat(2000) });
        let long = request("tools/call", with_version(long, CURRENT));
        assert_eq!(error(&long, None)["code"], -32020);

        for (text, code) in [("hello", -32700), ("[]", -32600), ("\u{feff}{}", -32700)] {
            let body = body(&answer_to(text.into(), None));
            assert_eq!(body["error"]["code"], code, "{text}");
        }
    }
}
