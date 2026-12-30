// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use mlua::chunk::Compiler;
use modules::assemble;
use script_api::{Error, Function, Functions, Kind, Languages, Limits, Parameter, Problem, Value};
use script_checks::{Mistake, Scripts, check};
use script_luau::LuauModule;
use std::time::{Duration, Instant};

const SCRIPTS: Scripts = Scripts {
    file_ending: "luau",
    echo: "
        function run_text(a) return echo(a) end
        function run_number(a) return echo_number(a) end
        function run_bool(a) return echo_bool(a) end
        function run_vector(a) return echo_vector(a) end
        function run_entity(a) return echo_entity(a) end
        function run_player(a) return echo_player(a) end
        function run_list(a) return echo_list(a) end
        function run_nothing() return echo() end",
    swap: "
        function run(text, number)
            local a, b = swap(text, number)
            return a, b
        end",
    turn: "function run(list) return { list[2], list[1] } end",
    repeat: "function run(a) return a, a, a, a end",
    call_while_loading: r#"echo("loading")"#,
    remember: r#"
        local text = "a"
        function run()
            text ..= "a"
            return text
        end"#,
    broken: Mistake {
        source: "function run()\n  local = 5\nend",
        line: 2,
    },
    fail: Mistake {
        source: "-- This will not go well.\nfunction run()\n  error('out of luck')\nend",
        line: 3,
    },
    wrong_kind: Mistake {
        source: "function run()\n  echo(5)\nend",
        line: 2,
    },
    too_many: Mistake {
        source: "function run()\n  echo('a', 'b')\nend",
        line: 2,
    },
    unknown: Mistake {
        source: "function run()\n\n  missing()\nend",
        line: 3,
    },
    refused: Mistake {
        source: "function run()\n  refuse()\nend",
        line: 2,
    },
    endless: "function run() while true do end end",
    endless_loading: "while true do end",
    recursion: "function run() return 1 + run() end",
    hoard: "
        local all = {}
        function run()
            while true do table.insert(all, { #all }) end
        end",
};

#[test]
fn it_passes_the_shared_checks() {
    check(&LuauModule, &SCRIPTS);
}

/// Loads a script that defines `run`, and calls that.
fn run(source: &str, limits: Limits) -> Result<Vec<Value>, Error> {
    let languages: Languages = assemble(&[&LuauModule]).unwrap().take().unwrap();
    let mut functions = Functions::<()>::default();
    let any = |name, kind| Parameter::new(name, kind, "Anything").optional();
    let describe = |name, inputs, results| Function {
        name,
        description: "For tests",
        inputs,
        results,
    };
    let echo = describe(
        "echo",
        vec![any("value", Kind::Text)],
        vec![any("same", Kind::Text)],
    );
    functions
        .register(echo, |(), inputs| Ok(inputs.to_vec()))
        .unwrap();
    let refuse = describe("refuse", vec![], vec![]);
    functions
        .register(refuse, |(), _| Err("not today".into()))
        .unwrap();
    let panics = describe("panic", vec![], vec![]);
    functions
        .register(panics, |(), _| panic!("the engine broke"))
        .unwrap();
    let milliseconds = Parameter::new("milliseconds", Kind::Number, "How long");
    let pause = describe("pause", vec![milliseconds], vec![]);
    let logic = |(): &mut (), inputs: &[Value]| {
        if let [Value::Number(milliseconds)] = inputs {
            std::thread::sleep(Duration::from_millis(*milliseconds as u64));
        }
        Ok(vec![])
    };
    functions.register(pause, logic).unwrap();
    let mut script = languages.load("a.luau", source, limits, &mut functions.on(&mut ()))?;
    script.call("run", &[], &mut functions.on(&mut ()))
}

const LIMITS: Limits = Limits {
    time: Duration::from_secs(5),
    memory: 8 << 20,
};

fn text(source: &str) -> String {
    match &run(source, LIMITS).unwrap_or_else(|error| panic!("{source}: {error}"))[..] {
        [Value::Text(text)] => text.clone(),
        other => panic!("{source}: {other:?}"),
    }
}

#[test]
fn only_plain_lists_reach_the_engine() {
    let list = |source: &str| match &run(source, LIMITS).unwrap()[..] {
        [Value::List(values)] => values.clone(),
        other => panic!("{source}: {other:?}"),
    };
    assert_eq!(list("function run() return {} end"), []);
    // A metatable can't pretend that there is more, nor run anything.
    let hidden = "local lies = setmetatable({ 1, x = 2 }, {
            __index = function() while true do end end,
            __len = function() while true do end end,
            __iter = function() while true do end end,
        })
        function run() return lies end";
    assert_eq!(list(hidden), [Value::Number(1.0)]);

    let many = "local t = table.create(1001, 1) function run() return t end";
    for (source, expected) in [
        (many, "a list can have 1000 values"),
        ("function run() return { {} } end", "a list in it"),
        ("function run() return { 1, nil, 3 } end", "a hole"),
        ("function run() echo({ print }) end", "must be: text"),
        ("function run() return { run } end", "takes no function"),
        ("function run() echo({ 0/0 }) end", "must be: text"),
        ("function run() return { 0/0 } end", "not finite"),
    ] {
        let found = mistake(source);
        assert!(found.contains(expected), "{source}: {found}");
    }
    let mut full = "local t = {} t[1] = t for i = 1, 100 do t[i] = t end".to_string();
    full += " function run() return t end";
    assert!(mistake(&full).contains("a list in it"));
}

#[test]
fn copies_of_many_lists_count_as_memory() {
    // The same list 200 times takes little of the script's own memory.
    let source = "local t = table.create(1000, 1)
        local all = table.create(200, t)
        function run() echo(table.unpack(all)) end";
    let limits = Limits {
        memory: 2 << 20,
        ..LIMITS
    };
    let error = run(source, limits).unwrap_err();
    assert_eq!(error.problem, Problem::MemoryLimit);
}

fn mistake(source: &str) -> String {
    let error = run(source, LIMITS).expect_err(source);
    assert!(matches!(error.problem, Problem::Failed(_)), "{error}");
    error.to_string()
}

#[test]
fn nothing_outside_can_be_reached() {
    let missing = [
        "_G",
        "buffer",
        "collectgarbage",
        "debug",
        "dofile",
        "gcinfo",
        "getfenv",
        "integer",
        "io",
        "load",
        "loadfile",
        "loadstring",
        "newproxy",
        "os",
        "package",
        "print",
        "require",
        "setfenv",
        "shared",
        "string.dump",
        "string.pack",
        "string.unpack",
        "coroutine.finally",
    ];
    for name in missing {
        let source = format!("function run() return type({name}) end");
        assert_eq!(text(&source), "nil", "{name}");
    }
}

#[test]
fn the_library_and_the_engine_cannot_be_changed() {
    for change in [
        "string.find = nil",
        "getmetatable('').__index = {}",
        "getmetatable('').__index.find = nil",
        "rawset(table, 'sort', nil)",
        "table.clear(math)",
        "setmetatable(string, {})",
        "table.insert(coroutine, 1)",
    ] {
        let source = format!("function run()\n  {change}\nend");
        let message = mistake(&source);
        assert!(message.contains(":2: "), "{change}: {message}");
    }
    // Hiding a name changes only what the script itself sees.
    assert_eq!(
        text("echo = false function run() return type(echo) end"),
        "boolean"
    );
}

/// Compiled code starts with the number of its version, and Luau trusts it.
#[test]
fn compiled_code_is_refused() {
    for version in 0..=20 {
        let source = format!("{}\u{3}\0\0\0\0function run() end", char::from(version));
        let error = run(&source, LIMITS).unwrap_err();
        assert!(
            matches!(error.problem, Problem::Failed(_)),
            "{version}: {error}"
        );
    }
    let compiled = Compiler::new().compile("x = 1").unwrap();
    // Compiled code is text only by chance, but this one is long enough to try.
    let compiled = String::from_utf8_lossy(&compiled);
    assert!(matches!(
        run(&compiled, LIMITS).unwrap_err().problem,
        Problem::Failed(_)
    ));
}

#[test]
fn text_that_is_not_utf8_is_refused() {
    let to_engine = mistake("function run()\n  echo('\\xff')\nend");
    assert_eq!(to_engine, "a.luau:2: `echo`: a text is not UTF-8");
    let returned = mistake("function run() return '\\xff' end");
    assert_eq!(returned, "a.luau: a text is not UTF-8");
    let thrown = mistake("function run() error('\\xff!') end");
    assert_eq!(thrown, "a.luau:1: \u{fffd}!");
}

#[test]
fn a_caught_error_shows_nothing_of_the_engine() {
    let caught = |body: &str| {
        text(&format!(
            "function run()\n  local ok, e = pcall(function()\n    {body}\n  end)\n  \
             return typeof(e) .. ' ' .. tostring(e)\nend"
        ))
    };
    assert_eq!(caught("refuse()"), "string script:3: `refuse`: not today");
    assert_eq!(
        caught("echo(error)"),
        "string script:3: `echo`: the engine takes no function"
    );
    let many = "echo(table.unpack(table.create(300, 'a')))";
    assert_eq!(
        caught(many),
        "string script:3: 'echo' takes at most 200 values"
    );
    let hidden = "xpcall(refuse, function(e) error(e, 0) end) refuse()";
    assert!(!caught(hidden).contains(".rs"));
}

#[test]
fn messages_cannot_move_a_mistake_to_another_line() {
    let faked = mistake("function run()\n  error('script:99: broken', 0)\nend");
    assert_eq!(faked, "a.luau:2: broken");
    let in_library = mistake("function run()\n  string.find()\nend");
    assert!(
        in_library.starts_with("a.luau:2: invalid argument"),
        "{in_library}"
    );
    let table = mistake("function run()\n  error({})\nend");
    assert_eq!(table, "a.luau:2: the script failed with a table");
}

#[test]
fn a_script_cannot_pretend_to_be_out_of_memory() {
    let faked = mistake("function run() error('not enough memory', 0) end");
    assert_eq!(faked, "a.luau:1: not enough memory");
    mistake("function run() assert(false, 'not enough memory') end");
    let real = run("function run() return ('a'):rep(1e8) end", LIMITS).unwrap_err();
    assert_eq!(real.problem, Problem::MemoryLimit);
}

#[test]
fn a_script_can_go_on_after_it_caught_too_much_memory() {
    let source = "function run()
            local ok, e = pcall(string.rep, 'a', 1e8)
            return `{ok} {e}`
        end";
    assert_eq!(text(source), "false not enough memory");
}

#[test]
fn what_a_script_drops_does_not_count_for_long() {
    let source = "function run()
            local text = ''
            local kept = { string.rep('b', 1e6), string.rep('c', 1e6) }
            for i = 1, 2000 do text = string.rep('a', 1e6) .. i end
            return text:sub(-4)
        end";
    assert_eq!(text(source), "2000");
}

#[test]
fn a_panic_of_the_engine_goes_through_the_script() {
    let source = "function run() while true do pcall(panic) end end";
    let panic = std::panic::catch_unwind(|| run(source, LIMITS)).unwrap_err();
    assert_eq!(*panic.downcast_ref::<&str>().unwrap(), "the engine broke");
}

#[test]
fn coroutines_can_wait_inside_pcall_and_call_the_engine() {
    let source = "function run()
            local next = coroutine.wrap(function()
                pcall(function() coroutine.yield(echo('a')) end)
                return echo('b')
            end)
            return next() .. next()
        end";
    assert_eq!(text(source), "ab");
}

#[test]
fn the_library_still_works() {
    for (value, expected) in [
        "('a-b'):find('-', 1, true)",
        "2",
        "('key=value'):match('=(.+)')",
        "value",
        "(('aXbX'):gsub('X', string.lower))",
        "axbx",
        "table.concat(('a,b'):split(','), ' ')",
        "a b",
        "('x'):format()",
        "x",
        "('%d %s'):format(5, 'a')",
        "5 a",
    ]
    .as_chunks::<2>()
    .0
    .iter()
    .map(|[a, b]| (a, b))
    {
        assert_eq!(
            text(&format!("function run() return tostring(({value})) end")),
            *expected
        );
    }
    let sorted = "function run()
            local list = { 3, 1, 2 }
            table.sort(list)
            local up = table.concat(list)
            table.sort(list, function(a, b) return a > b end)
            return up .. table.concat(list)
        end";
    assert_eq!(text(sorted), "123321");
    let found = "function run()
            local a, b, same = {}, {}, setmetatable({}, { __eq = function() return true end })
            local other = setmetatable({}, getmetatable(same))
            return `{table.find({ a, b }, b)} {table.find({ a }, b)} {table.find({ 1, 2 }, 2)}`
                .. ` {table.find({ a, other }, same)}`
        end";
    assert_eq!(text(found), "2 nil 2 2");
    let start = "function run()
            local a = {}
            local all = setmetatable({ a, 2, a }, { __index = function() return a end })
            return `{table.find(all, a, 2)} {table.find(all, {})} {pcall(table.find, all, a, 0)}`
        end";
    assert_eq!(text(start), "3 nil false");
}

/// Everything here would run for minutes or for ever.
const ENDLESS: &[(&str, &str)] = &[
    (
        "caught",
        "while true do pcall(function() while true do end end) end",
    ),
    (
        "caught deeply",
        "local function f() pcall(f) while true do pcall(f) end end f()",
    ),
    ("handler", "xpcall(error, function() while true do end end)"),
    (
        "handlers",
        "local function f() xpcall(error, f) f() end while true do pcall(f) end",
    ),
    (
        "coroutine",
        "while true do coroutine.wrap(function() while true do end end)() end",
    ),
    (
        "coroutines that catch",
        "while true do coroutine.resume(coroutine.create(function()
            while true do pcall(coroutine.yield) end end)) end",
    ),
    ("repeat", "repeat until false"),
    ("iterator", "for _ in function() return 1 end do end"),
    ("library as an iterator", "for _ in rawequal, 1, 1 do end"),
    (
        "metamethod",
        "local t = setmetatable({}, { __index = function() while true do end end }) return t.a",
    ),
    (
        "sort",
        "table.sort(table.create(1e5, 1), function() while true do end end)",
    ),
    (
        "sort long texts",
        "local a, b = ('a'):rep(1e6) .. 'b', ('a'):rep(1e6) .. 'c'
        local list = table.create(5e4, a)
        for i = 1, 5e4, 2 do list[i] = b end
        table.sort(list)",
    ),
    (
        "sort by a slow function of the library",
        "local slow = setmetatable(table.create(5e4, 1), { __lt = table.clone })
        table.sort(table.create(5e4, slow))",
    ),
    (
        "sort with a slow function of the library",
        "table.sort(table.create(5e4, table.create(5e4, 1)), table.clone)",
    ),
    (
        "find by a slow function of the library",
        "local meta = { __eq = function(a, b) return rawequal(table.clone(a), b) end }
        local a = setmetatable(table.create(5e4, 1), meta)
        local b = setmetatable(table.create(5e4, 1), meta)
        table.find(table.create(5e4, a), b)",
    ),
    (
        "pattern",
        "('a'):rep(1e5):match(('a?'):rep(30) .. ('.-'):rep(20) .. 'b')",
    ),
    (
        "patterns",
        "while true do ('a'):rep(1e6):gsub('.', '%0') end",
    ),
    (
        "replace",
        "('a'):rep(1e5):gsub('a', function() while true do end end)",
    ),
    (
        "long texts",
        "while true do local _ = ('a'):rep(1e6):reverse():upper() end",
    ),
    (
        "compare",
        "local a, b = ('a'):rep(2e6) .. 'b', ('a'):rep(2e6) .. 'c' while a < b do end",
    ),
];

#[test]
fn nothing_escapes_the_time_limit() {
    let limits = Limits {
        time: Duration::from_millis(100),
        ..LIMITS
    };
    for (name, body) in ENDLESS {
        let start = Instant::now();
        let error = run(&format!("function run() {body} end"), limits).unwrap_err();
        let took = start.elapsed();
        println!("{name}: {took:?} {error}");
        assert_eq!(error.problem, Problem::TimeLimit, "{name}: {error}");
        assert!(took < Duration::from_secs(4), "{name} took {took:?}");
    }
}

#[test]
fn a_pause_is_not_the_fault_of_the_script() {
    let limits = Limits {
        time: Duration::from_millis(5),
        ..LIMITS
    };
    run("function run() pause(100) end", limits).unwrap();
    for endless in ["pause(10)", ""] {
        let start = Instant::now();
        let error = run(
            &format!("function run() while true do {endless} end end"),
            limits,
        );
        assert_eq!(error.unwrap_err().problem, Problem::TimeLimit);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}

/// Luau stops a script only at calls and loops, and these rows have neither.
#[test]
fn a_row_of_metamethods_is_stopped() {
    let limits = Limits {
        time: Duration::from_millis(100),
        ..LIMITS
    };
    for (metamethod, list, step) in [
        (
            "__add = table.concat",
            "table.create(2e5, '')",
            "_ = s + '' ",
        ),
        ("__add = table.clone", "table.create(5e4, 1)", "_ = s + s "),
        ("__add = table.clear", "table.create(2e5, 1)", "_ = s + s "),
        ("__add = table.remove", "table.create(2e5, 1)", "_ = s + 1 "),
        ("__add = table.unpack", "table.create(7e3, 1)", "_ = s + 1 "),
        (
            "__newindex = table.insert",
            "table.create(1e5, 1)",
            "s[1.5] = 1 ",
        ),
        ("__index = next", "table.create(2e5)", "_ = s[nil] "),
        ("__add = string.reverse", "{}", "_ = a + s "),
        ("__add = string.upper", "{}", "_ = a + s "),
        ("__add = string.lower", "{}", "_ = a + s "),
    ] {
        let source = format!(
            "local _, a, s = 1, ('a'):rep(1e5), setmetatable({list}, {{ {metamethod} }})
            {}",
            step.repeat(20_000)
        );
        let start = Instant::now();
        let error = run(&source, limits).unwrap_err();
        let took = start.elapsed();
        println!("{metamethod}: {took:?} {error}");
        assert_eq!(error.problem, Problem::TimeLimit, "{metamethod}: {error}");
        assert!(
            took < Duration::from_millis(600),
            "{metamethod} took {took:?}"
        );
    }
}

#[test]
fn addresses_are_hidden() {
    // No system uses the upper bits of an address, and four hidden ones are never
    // all without them by chance.
    let values = ["{}", "run", "echo", "coroutine.create(run)"];
    let shown = values.map(|value| text(&format!("function run() return tostring({value}) end")));
    assert!(
        shown.iter().any(|text| !text.contains(": 0x0000")),
        "{shown:?}"
    );
}

/// These can't be stopped while they work, so they must be refused or short.
#[test]
fn no_single_step_takes_long() {
    for (name, body) in [
        (
            "find",
            "return ('a'):rep(4e6):find(('a'):rep(1e6) .. 'b', 1, true)",
        ),
        (
            "find without specials",
            "return ('a'):rep(4e6):find(('a'):rep(1e6) .. 'b')",
        ),
        (
            "a long set",
            "return ('a'):rep(4e6):match('[' .. ('b'):rep(1e6) .. 'a]*c')",
        ),
        (
            "the longest set",
            "return ('a'):rep(2 ^ 20):match('[' .. ('%d'):rep(30) .. 'a]*')",
        ),
        (
            "split",
            "return ('a'):rep(4e6):split(('a'):rep(1e6) .. 'b')",
        ),
        (
            "gmatch",
            "return ('a'):rep(4e6):gmatch('[' .. ('b'):rep(1e6) .. 'a]*c')()",
        ),
        ("balance", "return ('('):rep(8000):find('%b()')"),
        ("back", "return (('a'):rep(1e3) .. 'b'):find('(a*)%1%1%1c')"),
        (
            "format",
            "local slow = setmetatable(table.create(2e5, ''), { __tostring = table.concat })
            return ('%*'):rep(1e5):format(table.unpack(table.create(1e5, slow)))",
        ),
        ("move", "return table.move({}, 1, 2 ^ 31 - 2, 1, {})"),
        (
            "move far",
            "return table.move({}, -2 ^ 31 + 2, -1, 2 ^ 30, {})",
        ),
        ("unpack", "return table.unpack({}, 1, 1e8)"),
        ("create", "return table.create(2 ^ 31 - 1, 1)"),
        (
            "many results",
            "return table.unpack(table.create(1e5, 'a'))",
        ),
        ("concat", "return table.concat({}, 'a', 1, 2 ^ 31 - 1)"),
        ("repeat nothing", "return (''):rep(2 ^ 31 - 1)"),
    ] {
        let start = Instant::now();
        let result = run(&format!("function run() {body} end"), LIMITS);
        let took = start.elapsed();
        println!("{name}: {took:?}");
        assert!(took < Duration::from_secs(4), "{name} took {took:?}");
        let out_of_time = result.is_err_and(|error| error.problem == Problem::TimeLimit);
        assert!(!out_of_time, "{name}");
    }
}
