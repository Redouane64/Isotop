# Scripts

Scripts are written in [Luau](https://luau.org), a small typed language made for games. No game runs them yet: [functions of the world](https://github.com/Redouane64/Isotop/issues/37) come first. The crate `script_luau` can already load and call them.

```luau
local visitors = 0

function greet(name)
	visitors += 1
	return `Hello {name}, you are number {visitors}`
end
```

The engine calls the global functions of a script, here `greet`. What is outside a function runs once, when the script is loaded. Each script has its own variables, and none sees those of another.

## What a script can use

- The functions that the engine describes.
- From Luau's [standard library](https://luau.org/library): `bit32`, `coroutine`, `math`, `string` without `pack` and `unpack`, `table`, `utf8`, `vector`, and the basic functions such as `pairs` and `pcall`. `crates/script_luau/src/sandbox.rs` has the whole list.

Files, the network, the system, the clock, `print`, `require`, `loadstring` and compiled code are left out.

Positions are Luau's own `vector`. A script can keep an entity, compare it and use it as a key, but not make one. Text for the engine has to be UTF-8.

## Limits

The engine gives every script a time for each call and an amount of memory. A script that takes more is stopped for good, also if it catches its errors. Some functions have limits of their own, because Luau can't interrupt them:

- `string.find`, `match`, `gmatch`, `gsub` and `split`: the length of the text times the length of the pattern is at most 67,108,864 (2^26).
- `string.format`, and every function between a script and the engine: at most 200 values.

Two things can still take longer than the time limit:

- **Reading a script** is not interrupted, and its memory is not counted. That is why a script can have at most 256 KB.
- **Many comparisons or joins of long texts in a row**, without a call or a loop between them. With 8 MB of memory, a script written for this ran 8 seconds after a limit of 1 second.

[Issue 160](https://github.com/Redouane64/Isotop/issues/160) is about closing them.

## Building it

The Cargo feature `luau` adds scripts to a program, and is off for now:

    cargo run --release -p isotope_game --features luau

It needs a C++ compiler. On Linux, the program then also needs the C++ library `libstdc++.so.6`, which has to be solved before the feature is on by default.
