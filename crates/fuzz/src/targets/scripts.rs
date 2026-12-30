// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Scripts of a game or a map, which can come from a stranger.

use crate::{Shape, Target};
use modules::{Module, assemble};
use script_api::{Error, Function, Functions, Kind, Languages, Limits, Parameter, Problem, Value};
use std::time::Duration;

const LIMITS: Limits = Limits {
    time: Duration::from_millis(20),
    memory: 4 << 20,
};

const VALUES: &str = r##"local count , names = 0 , { "a" , "b" }
type Point = { x : number , y : number ? }
local function add ( a : number , ... ) : number
return a + select ( "#" , ... )
end
function run ( text , number )
count += add ( number , 1 , 2 )
local place = vector.create ( 1 , count , -3 ) * 2
names [ # names + 1 ] = echo ( text ) or `{ count } things`
for i , name in names do
if i % 2 == 0 and name ~= "b" then continue end
count = math.max ( count , # name )
end
return table.concat ( names , "," ) , place , count , nil , true
end
"##;

const CONTROL: &str = r##"--[[ Everything that waits , fails or repeats ]]
local seen = setmetatable ( { } , { __index = function ( t , k ) return k end , __lt = rawequal } )
local wait = coroutine.wrap ( function ( ... )
while true do pcall ( coroutine.yield , ... ) end
end )
function run ( text )
wait ( text )
local ok , why = pcall ( error , { text } )
local fixed = xpcall ( echo , function ( e ) return tostring ( e ) end , 5 )
repeat ok = not ok until ok
table.sort ( { 3 , 1 , 2 } , function ( a , b ) return a > b end )
return ( string.gsub ( text , "%w+" , seen ) ) , string.format ( "%5.1f %q" , 1.5 , text )
end
"##;

pub const SCRIPT: Target = Target {
    name: "script",
    // The interface takes text, which `tests/readers.rs` does not look for.
    readers: &[],
    shape: Shape::Text(&[
        "(",
        ")",
        "{",
        "}",
        "[[",
        "]]",
        "..",
        "...",
        "=",
        "==",
        "<",
        "#",
        "`{",
        "::",
        "?",
        "end",
        "function",
        "function(...)",
        "while true do",
        "for _ in",
        "do",
        "then",
        "return",
        "local",
        "type",
        "echo",
        "echo(",
        "run",
        "run(...)",
        "self",
        "nil",
        "0/0",
        "1e308",
        "2^53",
        "\"\\xff\"",
        "\"[%a\"",
        "\"%f[%w]%b()(.-)%1\"",
        "string.rep(\"a\",1e6)",
        "string.rep",
        "string.find",
        "string.split",
        "string.format",
        "table.create(1e5,1)",
        "table.create",
        "table.move",
        "table.unpack",
        "table.clone",
        "table.freeze",
        "table.sort",
        "table.find",
        "coroutine.create",
        "coroutine.resume",
        "coroutine.close",
        "coroutine.running()",
        "setmetatable",
        "getmetatable(\"\")",
        "rawset",
        "utf8.codes",
        "vector.zero",
        "pcall",
        "xpcall",
        "error",
        "@native",
        "\u{1b}",
        "\0",
    ]),
    seeds: || vec![VALUES.into(), CONTROL.into()],
    max_len: 64 << 10,
    // Also what waits to be given to the engine, and the texts of errors.
    max_memory: 32 << 20,
    max_time: Duration::from_secs(10),
    run,
};

fn run(input: &[u8]) -> bool {
    let languages: Languages = assemble(&[&script_luau::LuauModule])
        .unwrap()
        .take()
        .unwrap();
    let name = script_luau::LuauModule.info().name;
    let file = format!("a.{}", name.trim_start_matches("script_"));

    let mut functions = Functions::default();
    let value = Parameter::new("value", Kind::Text, "Any text").optional();
    let echo = Function {
        name: "echo",
        description: "Returns its input",
        inputs: vec![value.clone()],
        results: vec![value],
    };
    let logic = |(): &mut (), inputs: &[Value]| Ok(inputs.to_vec());
    functions.register(echo, logic).unwrap();

    let source = String::from_utf8_lossy(input);
    let lines = source.split('\n').count();
    let check = |error: Error| {
        assert!(error.line.is_none_or(|line| (1..=lines).contains(&line)));
        if let Problem::Failed(message) = &error.problem {
            assert!(!message.contains(".rs"), "{message}");
        }
    };
    let mut script = match languages.load(&file, &source, LIMITS, &mut functions.on(&mut ())) {
        Ok(script) => script,
        Err(error) => {
            check(error);
            return false;
        }
    };
    let inputs = [Value::Text("two words".into()), Value::Number(2.0)];
    for _ in 0..2 {
        match script.call("run", &inputs, &mut functions.on(&mut ())) {
            Ok(results) => {
                let made = |value: &Value| matches!(value, Value::Entity(_));
                assert!(!results.iter().any(made), "a script made an entity id");
            }
            Err(error) => check(error),
        }
    }
    true
}
