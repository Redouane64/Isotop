# Guide for coding agents

## Check your work

    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cargo run -p host -- soft room.png   # then look at the picture

`soft` draws on the CPU, so it works without a graphics card. `gl` needs an OpenGL driver; Mesa's software driver is enough.

## Rules

- Everything is a module behind an interface. Game code depends on interfaces, never on an implementation such as `render_gl`. A test enforces this.
- Only programs (`host` today) choose which modules are included. Each program builds to one executable.
- Nothing specific to a graphics system goes in `render_api`: no OpenGL objects, shaders or projection matrices.
- `render_gl` must work on OpenGL 3.1. Check with `MESA_GL_VERSION_OVERRIDE=3.1 MESA_GLSL_VERSION_OVERRIDE=140 cargo test -p host`.
- Treat maps, models, packets and scripts as hostile: check sizes and indices, and return an error instead of panicking.
- Report what happens with `tracing` events, not `println!`, and put values in fields: `tracing::info!(map, "map loaded")`. Never log personal data.
- After a failed run, read the newest file in `logs/`: one JSON object per line, plus a crash report if it panicked.
- Start every Rust file with the two license lines that the existing files have. CI checks this.
- Any capability a person gets in the editor must also be available as a command, so agents can use it.

## Add a renderer

1. Create a crate that implements `render_api::Renderer` and exports a `BACKEND`.
2. Add it, behind a Cargo feature, to `BACKENDS` in `crates/host/src/lib.rs`.
3. Pass `crates/host/tests/backends.rs`, which compares it with `soft`.
