// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts can reach: the names below and the functions of the engine.

use mlua::{Function, Lua, LuaOptions, Result, StdLib, Table, Value, ffi};
use std::hash::{BuildHasher, RandomState};

/// Left out are files, the system, the clock, output, other people's compiled
/// code, access to the environment of other functions, and raw memory.
#[rustfmt::skip]
const GLOBALS: &[&str] = &[
    "assert", "error", "getmetatable", "ipairs", "next", "pairs", "pcall", "rawequal", "rawget",
    "rawlen", "rawset", "select", "setmetatable", "tonumber", "tostring", "type", "typeof",
    "xpcall",
];

#[rustfmt::skip]
const LIBRARIES: &[(&str, &[&str])] = &[
    ("bit32", &[
        "arshift", "band", "bnot", "bor", "btest", "bxor", "byteswap", "countlz", "countrz",
        "extract", "lrotate", "lshift", "replace", "rrotate", "rshift",
    ]),
    ("coroutine", &["close", "create", "isyieldable", "resume", "running", "status", "wrap", "yield"]),
    ("math", &[
        "abs", "acos", "asin", "atan", "atan2", "ceil", "clamp", "cos", "cosh", "deg", "exp",
        "floor", "fmod", "frexp", "huge", "isfinite", "isinf", "isnan", "ldexp", "lerp", "log",
        "log10", "map", "max", "min", "modf", "noise", "pi", "pow", "rad", "random", "randomseed",
        "round", "sign", "sin", "sinh", "sqrt", "tan", "tanh",
    ]),
    ("string", &[
        "byte", "char", "find", "format", "gmatch", "gsub", "len", "lower", "match", "rep",
        "reverse", "split", "sub", "upper",
    ]),
    ("table", &[
        "clear", "clone", "concat", "create", "find", "freeze", "insert", "isfrozen", "move",
        "pack", "remove", "sort", "unpack",
    ]),
    ("utf8", &["char", "charpattern", "codepoint", "codes", "len", "offset"]),
    ("vector", &[
        "abs", "angle", "ceil", "clamp", "create", "cross", "dot", "floor", "lerp", "magnitude",
        "max", "min", "normalize", "one", "sign", "zero",
    ]),
];

/// Whether Luau itself brings a global variable with this name.
pub fn has(name: &str) -> bool {
    GLOBALS.contains(&name) || LIBRARIES.iter().any(|(library, _)| *library == name)
}

/// A Luau with only the names above. Nothing can be added or changed for others
/// once `Lua::sandbox` is on.
pub fn create() -> Result<Lua> {
    let libraries = StdLib::BIT
        | StdLib::COROUTINE
        | StdLib::MATH
        | StdLib::STRING
        | StdLib::TABLE
        | StdLib::UTF8
        | StdLib::VECTOR;
    let lua = Lua::new_with(libraries, LuaOptions::new())?;
    hide_addresses(&lua)?;
    let globals = lua.globals();
    let names = LIBRARIES.iter().map(|(name, _)| *name);
    keep(
        &globals,
        &names.chain(GLOBALS.iter().copied()).collect::<Vec<_>>(),
    )?;
    for (library, names) in LIBRARIES {
        keep(&globals.get(*library)?, names)?;
    }
    Ok(lua)
}

/// `tostring({})` shows the address of a table, and random numbers start from
/// another one. Addresses help to attack a program through any other mistake.
fn hide_addresses(lua: &Lua) -> Result<()> {
    let random = RandomState::new();
    let [a, b, c, d, seed] = [0, 1, 2, 3, 4].map(|i| random.hash_one(i));
    // SAFETY: `state` is valid during the call, which only stores the key. It
    // neither unwinds nor touches the stack.
    unsafe {
        lua.exec_raw::<()>((), |state| {
            ffi::lua_setpointerencodekey(state, a, b, c, d);
        })?;
    }
    let math: Table = lua.globals().get("math")?;
    math.get::<Function>("randomseed")?.call(seed as i32)
}

fn keep(table: &Table, names: &[&str]) -> Result<()> {
    let keys: Vec<Value> = table
        .pairs::<Value, Value>()
        .map(|pair| Ok(pair?.0))
        .collect::<Result<_>>()?;
    for key in keys {
        let kept = key
            .as_string()
            .is_some_and(|key| names.iter().any(|name| *key == **name));
        if !kept {
            table.raw_remove(key)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_listed_exists_and_nothing_else() {
        let lua = create().unwrap();
        let count = |table: Table| table.pairs::<Value, Value>().count();
        let globals = lua.globals();
        assert_eq!(count(globals.clone()), GLOBALS.len() + LIBRARIES.len());
        for (library, names) in LIBRARIES {
            assert_eq!(
                count(globals.get(*library).unwrap()),
                names.len(),
                "{library}"
            );
        }
    }
}
