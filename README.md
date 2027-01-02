# Isotope

A modular game engine, and a first-person game built with it, inspired by Half-Life. Written in Rust.

![Six players in a pump station, with a train above the water and an open door to a reactor](docs/screenshots/multiplayer.png)

This is an early start: players on a dedicated server see each other walk around, open doors and ride lifts and trains. Doors, lifts and buttons can be heard where they are. The engine has no weapons of its own, but [a game can build them from scripts](docs/weapons.md), as `examples/showcase` does. [The editor](docs/editor.md) builds maps with the mouse and shows them as players see them.

**New here?** [Make your first game](docs/getting-started.md) leads from nothing to a small game that you can give to others.

| | |
|---|---|
| ![A player rides a train](docs/screenshots/train.png) | ![A door has opened for a player](docs/screenshots/door-open.png) |
| ![A lift has taken a player up](docs/screenshots/lift-up.png) | ![Glass in front of a store](docs/screenshots/glass.png) |

[More pictures](docs/screenshots/README.md) show what works so far. Most are of the example project in `examples/showcase`, which you can play too:

    cargo run --release -p isotope_game -- --project examples/showcase

Its annex, behind the door in the south wall of the reactor, has weapons made of scripts, a range, a lab and a room for sounds, and new features are tried there. `examples/last-train` is a game to play, alone or with up to eight: three fuses, one train, and a way out of a rail yard. This opens it for two players:

    cargo run --release -p isotope_editor -- --workspace examples play-map --folder last-train --players 2

![The rail yard of Last Train at dusk](docs/screenshots/last-train-yard.png)

`examples/crossfire` is a large map with a courtyard and a bunker. `examples/game-modes` has two [game modes](docs/scripts.md#game-modes) made of scripts, and `examples/menus` has [menus](docs/menus.md#start-from-the-example) for your own game.

<a id="build-it"></a>Building it needs [Rust](https://rustup.rs). On Linux, it also needs a C and a C++ compiler, `pkg-config` and the headers of ALSA:

    sudo dnf install gcc gcc-c++ pkgconf-pkg-config alsa-lib-devel   # Fedora
    sudo apt-get install gcc g++ pkg-config libasound2-dev           # Debian and Ubuntu

The error `failed to find tool "c++"` means that the C++ compiler is missing. Only [Luau scripts](docs/scripts.md#building-it) need it, and programs can be built without them.

<a id="libraries"></a>To run on Linux, the programs need some system libraries. Most desktops have them all; this installs what is missing:

    # Fedora
    sudo dnf install alsa-lib libglvnd-egl libstdc++ libwayland-client libwayland-egl libX11 libX11-xcb libXcursor libXi libxkbcommon libxkbcommon-x11 mesa-dri-drivers mesa-libEGL
    # Debian and Ubuntu
    sudo apt-get install libasound2t64 libegl1 libgl1-mesa-dri libstdc++6 libwayland-client0 libwayland-egl1 libx11-6 libx11-xcb1 libxcursor1 libxi6 libxkbcommon0 libxkbcommon-x11-0

Before Debian 13 and Ubuntu 24.04, `libasound2t64` is called `libasound2`. If a library for the window or OpenGL is missing, the game and the editor say which package to install. Without `libasound.so.2`, which only the game needs, or `libstdc++.so.6`, the system itself stops a program with `error while loading shared libraries`. The server needs only `libstdc++`.

The game itself starts in the first room:

    cargo run --release -p isotope_game                          # play alone
    cargo run --release -p isotope_server                        # start a server
    cargo run --release -p isotope_game -- --connect 127.0.0.1   # join it, once for each player

Click to look around and press Esc to free the mouse. W A S D move, Space jumps, Control ducks, Shift walks, E uses, pulls or picks up what you look at, the left mouse button throws it, and V changes the camera. F3 shows frame times and your position, then [where the time goes](docs/performance-view.md), and then [how good the connection is](docs/network-view.md). The key left of 1 opens the [console](docs/console.md). F11 or Alt+Enter switches full screen; on macOS, it is Control+Command+F. To make a game of your own, follow [the guide](docs/getting-started.md), or create a project and play it:

    cargo run --release -p isotope_editor -- create-project --folder my-game --author "Your name"
    cargo run --release -p isotope_game -- --project my-game

[docs/projects.md](docs/projects.md) explains what is in it, and [docs/commands.md](docs/commands.md) what else `isotope_editor` can do. [docs/agents.md](docs/agents.md) says how to connect a coding agent to it. All programs explain their options with `--help`.

<a id="ready-made-programs"></a>Every change to the code on `main` also leaves ready-made programs for Windows, Linux and macOS (Apple silicon) for 7 days: open its run under [Actions](https://github.com/Redouane64/Isotop/actions/workflows/ci.yml?query=branch%3Amain) and scroll to Artifacts. You have to be signed in to GitHub. They need nothing installed (on Linux, nothing beyond [some libraries](#libraries) that most desktops from 2022 or later have), but Windows and macOS warn about them because they are not signed yet.

    cargo run -p isotope_editor -- screenshot --output room.png   # draw a map without a window
    cargo test --workspace

| Crate | Role |
|---|---|
| `isotope_game`, `isotope_server` | The game and the [dedicated server](docs/servers.md) |
| `isotope_editor` | The Isotope Editor: a [command line](docs/commands.md), and a [window](docs/editor.md) that shows maps while they change |
| `game_client`, `game_server`, `game_shared`, `game_start` | The game: the player's side, the server's side, the packets between them, and what starts it all in the game and the editor, with [limits on abuse](docs/multiplayer-security.md) |
| `camera_api` | Interface for [cameras](docs/architecture.md#cameras), and what they share: staying out of walls, and aiming. `cameras` follows the player and looks over the shoulder. |
| `content` | The engine's own maps and textures, and the maps and materials of projects |
| `ui` | Draws [text and interface elements](docs/interface.md) on top of the 3D view |
| `ui_egui` | Draws the [window of the editor](docs/editor.md) with egui, only in the editor |
| `editor_api` | Interface for [panels, menu entries and tools](docs/editor.md#panels-menu-entries-and-tools-of-modules) that modules add to the window of the editor. `entity_tools` places entities, lights and player starts, `asset_browser` shows materials and textures, `package_panel` adds and removes packages, and `project_texts` changes menus, settings and other texts. |
| `highlight_api` | Interface for the [colors of texts](docs/editor.md#change-menus-controls-and-other-files) in the editor. `highlight_toml` has those of TOML, and each scripting language brings its own. |
| `render_api` | Interface for drawing: `render_gl` uses OpenGL, `render_soft` the CPU |
| `audio_api` | Interface for sound: `audio_mixer` calculates what is heard, and `audio_device` plays it on the sound device. In the editor on Linux, `audio_program` has a program of the system play it. `audio_silent` is for tests and measurements |
| `platform_api` | Interface for window and input: `platform_winit` is real, `platform_test` plays a script. `controllers` reads [game controllers](docs/controls.md#controllers). |
| `physics_api` | Interface for movement: `physics_classic` feels like Half-Life |
| `rigid_api` | Interface for what falls and turns freely, such as players who go limp: `rigid_small` calculates it. Only the server does, and a program can leave it out. |
| `net_api` | Interface for packets: `net_udp` is real, `net_memory` stays inside one program, `net_noise` encrypts what another one carries |
| `map_api` | What a map is: `map_text` reads [our text format](docs/maps.md), `map_build` calculates its triangles and light, `map_visibility` what can be seen from where |
| `paths` | Calculates the [paths of a map](docs/maps.md#paths): how long one is, and where it leads at any distance |
| `box_tree` | Finds the shapes near a place quickly, for physics and the light on players |
| `assets` | Finds, converts and reloads [content by name](docs/assets.md): `texture_png` reads PNG pictures, `texture_jpeg` reads the JPEG pictures in models, `material_toml` reads [materials](docs/materials.md), `model_gltf` reads [models](docs/models.md), `sound_wav` reads [sounds](docs/assets.md#sounds), `music_ogg` reads [music](docs/assets.md#music) |
| `model_reduce` | Makes [heavy models](docs/models.md#heavy-models) lighter, only in the editor |
| `world` | Every door, enemy, item and player, and the rules for running them |
| `mechanisms` | [Doors, lifts, trains, buttons and triggers](docs/maps.md#doors-lifts-trains-buttons-and-triggers) |
| `game_scripts` | Lets [scripts](docs/scripts.md) define what entities do |
| `view_scripts` | Runs the [scripts that draw](docs/view-scripts.md) on the screen of each player |
| `item_scripts` | Runs the [scripts of items](docs/item-scripts.md) that players hold |
| `script_api` | Interface for scripting languages: `script_luau` runs [Luau](docs/scripts.md), `script_checks` tests a language, `script_toy` is one for tests, and `script_process` runs scripts from servers in a restricted process |
| `project` | The [folder and settings](docs/projects.md) of a game |
| `settings` | What [players choose](docs/settings.md), by name, and where it is stored |
| `texts` | The [translations](docs/translations.md) of a game |
| `recordings` | The [files of recorded games](docs/recordings.md) |
| `saves` | The [files of saved games](docs/saves.md) |
| `packages` | Puts a project into [one file](docs/packages.md) to share, and such files into other projects |
| `programs` | Puts the content of a game into [ready-made programs](docs/export.md) for Windows, Linux and macOS |
| `benchmarks` | The work that [performance is measured](docs/performance.md) with |
| `commands` | Named commands with checked input, for people and coding agents |
| `mcp` | Lets [coding agents](docs/agents.md) use the commands, only in the editor |
| `modules` | Builds a program from a list of modules |
| `diagnostics` | Logging and crash reports for every program |

Programs write logs and crash reports to [your own folder for them](docs/commands.md#logs-and-crash-reports). Set `ISOTOPE_LOG=debug` to see more in the console.

The design is in [docs/architecture.md](docs/architecture.md), and planned work is in the [milestones](https://github.com/Redouane64/Isotop/milestones). Coding agents should read [AGENTS.md](AGENTS.md).

## License

[MIT](LICENSE), copyright (c) 2026 Redhouane Sobaihi. The [fonts](crates/ui/fonts/README.md) in the programs have the SIL Open Font License. Each program [prints the licenses](docs/commands.md#licenses) of everything it contains.
