# Isotope

A modular game engine, and a first-person game built with it, inspired by Half-Life. Written in Rust.

This is an early start: one lit room, drawn through a single interface by two interchangeable renderers. There is no window, input, sound or networking yet, and it has only been run on Linux.

    cargo run -p host -- auto room.png   # draw the room and save a screenshot
    cargo run -p host -- soft room.png   # same, on the CPU
    cargo test --workspace

| Crate | Role | Depends on |
|---|---|---|
| `render_api` | The renderer interface | no other crate here |
| `render_gl` | OpenGL renderer | `render_api` |
| `render_soft` | CPU renderer for tests and screenshots | `render_api` |
| `commands` | Every action as a named command, for people and coding agents | no other crate here |
| `diagnostics` | Logging and crash reports for every program | no other crate here |
| `game_room` | Stand-in game | `render_api` |
| `host` | Program that picks the modules | all of them |

Programs write logs and crash reports to `logs/`. Set `ISOTOPE_LOG=debug` to see more in the console.

The design is in [docs/architecture.md](docs/architecture.md), and planned work is in the [milestones](https://github.com/Redouane64/Isotop/milestones). Coding agents should read [AGENTS.md](AGENTS.md).

## License

[MIT](LICENSE), copyright (c) 2026 Redhouane Sobaihi.
