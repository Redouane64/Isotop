# Fuzzing

Maps, projects and packets can come from strangers. The `fuzz` crate takes valid ones, damages them, and gives them to every function that reads outside data. A reader fails if it panics, takes too long, uses more memory than its limit, or returns something it should have refused.

## Run it

    cargo test -p fuzz                               # what every change must pass: 3 seconds a target
    cargo run --profile fuzz -p fuzz -- 600          # 10 minutes a target, new inputs every time
    cargo run --profile fuzz -p fuzz -- 600 server   # only this target
    cargo run --profile fuzz -p fuzz -- help         # list the targets

Two targets run at once. The checks on GitHub run the short pass on Linux and Windows, but not on macOS, where a minute costs ten times as much. The `Fuzz` workflow runs all of them every Monday, for 100 seconds each. Start it by hand on GitHub to choose a longer time.

## When it finds something

The error names the file with the input, in `target/fuzzing`. After a run on GitHub it is in the artifact `failing-inputs`.

1. Move the file to `crates/fuzz/failures/<target>/`, with a name that says what is wrong. `cargo test -p fuzz` now fails every time.
2. Fix the reader, and leave the file there. Every later run reads it first.

A hang, too much memory or a stack overflow ends the whole run, so other inputs in `target/fuzzing` may only be the ones that were being read at that moment. The message names the target, except after a stack overflow: then try each input.

## Add a reader

`crates/fuzz/tests/readers.rs` fails when a function that reads outside data has no target. Add a `Target` in `crates/fuzz/src/targets`:

- **Seeds** are valid inputs that use every feature of the format. The run fails if the reader refuses one.
- **Shape** says how to damage an input: one packet, a list of packets, or lines of words.
- **Run** calls the reader and checks what it returns. The more it checks, the more it finds.

If the function only looks like a reader, list it in `NOT_READERS` with the reason. The test recognises readers by their arguments and the functions they call, so it can miss one that gets its data in an unusual way.

## Why not cargo-fuzz

It needs nightly Rust and does not run in ordinary tests or as easily on Windows. This crate runs on stable Rust everywhere the tests do. What it gives up is guidance: `cargo-fuzz` measures which code each input reaches and favours inputs that reach more. Here, inputs that were accepted are damaged further, and well-chosen seeds have to do the rest.
