# Guide for coding agents

Read [docs/architecture.md](docs/architecture.md) for the design and the reasons behind it.

## Pick up an issue

1. List the issues that are ready, with nothing open that they depend on, and choose from the lowest-numbered milestone. Prefer `priority: high`.

       gh api --paginate 'repos/Redouane64/Isotop/issues?state=open&per_page=100' --jq '.[]
         | select(.pull_request == null and .issue_dependencies_summary.blocked_by == 0)
         | select(any(.labels[]; .name == "status: in progress") | not)
         | [.number, .milestone.title, .title, ([.labels[].name] | join(", "))] | @tsv'

2. Skip issues labelled `needs: owner`, unless the owner asked you to prepare them.
3. Add the label `status: in progress`, so that nobody else starts it.
4. Work on a branch, and keep to the scope in the issue. Open a new issue for anything else you find.
5. Open a pull request into the [batch branch](#work-in-batches) with `Closes #<number>`. Say how each "Done when" line was checked, and name any that could not be.
6. If you stop before finishing, remove the label and write down what is left.

An issue labelled `size: L` may need several pull requests. If a design decision turns out wrong, explain it in the issue instead of quietly doing something else.

## Work in batches

GitHub's checks run once for a batch of about ten finished tasks, not for every change:

1. Create a branch `batch/<topic>` from `main`, unless one is open. Pull requests for single tasks go into it. No checks run for them, so run [your own](#check-your-work) before each merge, on Linux.
2. When the batch is complete, open a draft pull request from it into `main`. Repeat every `Closes #<number>` in its description, because GitHub closes issues only from there. Add [pictures](#show-what-you-built) of what people can now see, if anything.
3. Bring in the newest `main`, then mark the pull request ready. This starts the checks on Linux and Windows, and `Performance`. Opening a pull request or pushing to it starts nothing.
4. If a check fails, push all repairs together. Then turn the pull request back into a draft and mark it ready again. The checks must pass on the last commit before the merge.
5. Merge with a merge commit, so that every task stays a commit of its own and a failure can be traced to it. The merge starts the checks once more, with macOS.

For a risky change, such as one that depends on the operating system, start the `CI` workflow by hand on its branch, with macOS if needed. An urgent repair may go to `main` in a pull request of its own, with steps 3 to 5.

## Check your work

    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    .github/clippy-other-systems.sh                              # Clippy for Windows and macOS, on Linux
    cargo test --workspace

If your change affects what people see, you can check it with a quick picture. Don't commit it:

    cargo run -p isotope_editor -- screenshot --output room.png

The [command line](docs/commands.md) also creates projects, compiles maps and plays them without a window. Only the commands that edit maps and other texts replace a file, so delete an old picture first. Add `--json` for results and errors that are easy to parse. Agents can also use these commands [through MCP](docs/agents.md). To see a map of your own, create a project and add `--folder`; [docs/maps.md](docs/maps.md) explains the format. `crates/isotope_game/tests/multiplayer.rs` shows how to play the game from code, with scripted input and a bad network, and look at the result.

Add `--renderer` to choose one. `soft` draws on the CPU, so it works without a graphics card. `gl` needs an OpenGL driver; Mesa's software driver is enough.

The macOS check runs only after a merge to `main` or by hand, because it costs the most. Look at the run on `main` after merging, and repair a failure there before starting other work.

The `Performance` check on a batch warns about slowdowns without failing. Look at its summary, and explain a clear slowdown in the pull request. [docs/performance.md](docs/performance.md) shows how to run it yourself.

## Show what you built

Most tasks need no screenshots. Finish, commit and push the code first; a picture never holds up a pull request.

- **Needed** only when a change affects what people see: rendering, lighting, materials, models, animation, map geometry or props, and on-screen interface. Issues for such work have the label `needs: screenshot`. Add it to new ones that qualify.
- **Never** for anything else, such as networking, scripting, sound, physics, file formats, MCP commands, CI, tests, refactoring or documentation. Tests are the proof there.
- **Once per batch:** whoever completes the batch takes the pictures, before marking its pull request ready. Take one for each visible feature, or one before and one after a visual repair. Pull requests for single tasks have none, and reviewers don't ask for them there.

How to add them:

- Save them as PNG in `docs/screenshots`, named after the feature, such as `glass.png`, and list them with one line each in `docs/screenshots/README.md`. Use `isotope-editor screenshot`, 1280 x 720. Keep one current picture per feature, and replace it when the feature changes. The picture from before a repair is only for the pull request, so commit it first and replace it with the one from after.
- Show them in the batch's pull request with `![What it shows](https://github.com/Redouane64/Isotop/blob/<commit>/docs/screenshots/<name>.png?raw=true)`, using the commit that added the picture.
- Add the command to `docs/screenshots/take.sh`, so that the picture can be taken again. It can play first: see [Pictures of a game that plays](docs/commands.md#pictures-of-a-game-that-plays).
- Look at every picture first, and keep each one under 1 MB.

Try new features in `examples/showcase`, whether they can be seen or not. Its map says what is where.

## Change the documentation

`crates/isotope_editor/tests/documentation.rs` reads the examples of every page as the programs do and follows all links. `crates/isotope_game/tests/guide.rs` does what the [getting-started guide](docs/getting-started.md) says, step by step. Use a `text` fence for map lines with types that only a game has. `command-reference.md`, `entity-types.md` and `map-statements.md` are made from the code: `UPDATE_DOCS=1 cargo test -p isotope_editor --test references` writes them. [Another one](#change-what-a-saved-game-holds) writes `save-structure.md`.

## Rules

- The engine never defines the game. It offers building blocks, and each game decides what they become. See [The engine and the game](docs/architecture.md#the-engine-and-the-game), and ask its question about everything you add: would a very different game have to change the engine to get rid of this, or to do it another way? If so, it belongs in the project.
- Everything is a module behind an interface. Game code depends on interfaces, never on an implementation such as `render_gl`. A test enforces this.
- Every crate names its layer in its own `Cargo.toml`, as described in [Add a crate](#add-a-crate).
- Only programs (`isotope_editor`, `isotope_game` and `isotope_server`) choose which modules are included, each in a list called `MODULES`. Each program builds to one executable, and none depends on another.
- Nothing specific to a graphics system goes in `render_api`: no OpenGL objects, shaders or projection matrices.
- `render_gl` must work on OpenGL 3.1. Check with `MESA_GL_VERSION_OVERRIDE=3.1 MESA_GLSL_VERSION_OVERRIDE=140 cargo test -p isotope_editor`.
- Client and server must move players in exactly the same way. Raise `VERSION` in `game_shared::protocol` when packets, movement or game rules change.
- Raise the version in `RECIPE` in `crates/map_build/src/file.rs` when a map would get other triangles, light or areas. Otherwise players keep the old ones from their cache.
- Raise `IMPORTER` in `crates/isotope_editor/src/import.rs` when a Blender file would become another model. Otherwise projects keep the old ones.
- What a player can see must never disappear. After a change to `map_visibility`, run `RAYS=100 cargo test --release -p map_visibility`, which looks a hundred times as often as usual.
- Riders must never end up in a shape or beside their train. After a change to how players or movers move, run `MINUTES=30 cargo test --release -p isotope_game --test wagons`, which rides for 30 minutes instead of 2.
- Treat maps, models, packets and scripts as hostile: check sizes and indices, and return an error instead of panicking. Every function that reads outside data needs a [fuzz target](docs/fuzzing.md).
- Never write a test that depends on what is in `examples`, such as walking through a map or playing its scripts. Those maps are for prototyping and change all the time. Test the engine on a tiny map inside the test, such as one room with one lift, and take models and sounds from [`test-files`](test-files/README.md). A single test checks that every example map opens, and another enforces this rule.
- Report what happens with `tracing` events, not `println!`, and put values in fields: `tracing::info!(map, "map loaded")`. Never log personal data.
- To find out why frames are slow, use the [performance view](docs/performance-view.md). A module that can take long measures itself with `measurements::time`.
- To see what is invisible, such as collision, triggers or what a module decided, switch on [debugging shapes](docs/debug-shapes.md), also in a `screenshot` with `--show`. Any module can draw them with `debug_shapes::draw`.
- A program must call `diagnostics::serve` first in `main`, and end if it returns a code. Without that, crashes outside of Rust leave no report.
- After a failed run, read the newest file in the [folder for logs](docs/commands.md#logs-and-crash-reports): one JSON object per line, plus a crash report if it panicked.
- After adding, removing or updating a library, update the [license texts](docs/commands.md#licenses) in the programs. Do the same to solve a conflict in a `licenses.txt`; never merge it by hand. Add fonts and other files made by others to the same list.
- Start every Rust file with the two license lines that the existing files have. CI checks this.
- Any capability a person gets in the editor must also be available as a [command](docs/commands.md#add-a-command), so agents can use it. `crates/isotope_editor/tests/buttons.rs` lists the buttons with their commands.

## Change what a saved game holds

Saved games of players must load in every later version. [Structure of a saved game](docs/save-structure.md) lists what is in them. If you change a value in `crates/save_format/src/state.rs` or `info.rs`:

- **A new value** needs a default, which never changes, because files leave it out. If old games need something else, make it an `Option` that is `None` by default, and work it out from other values when the game is loaded.
- **A value that nobody needs** goes, and its name goes after `retired` in its record. It is never used again.
- **Another meaning, unit, kind or default:** raise `FORMAT` in `crates/save_format/src/lib.rs` by one, and add a `Step` that converts older files. A value that a file left out had the old default.
- **Another name for a type of entities or one of its properties**, such as those of doors in `crates/mechanisms`, needs a `Step` too, because files have these names. So does another meaning. No test notices this.

Then run `UPDATE_DOCS=1 cargo test -p save_format`. It writes the page and `crates/save_format/structure.txt`, or says what old files don't allow. Never edit or delete `structure.txt` to get around that.

## Add a crate

Say which layer it belongs to in its `Cargo.toml`:

    [package.metadata.isotope]
    layer = "core"

| Layer | Holds | May depend on |
| --- | --- | --- |
| `core` | World, module list, interfaces for physics, scripts, network and files | `core` |
| `interface` | Interfaces for rendering, audio and platform | `interface` |
| `rules` | Game rules and content shared with the server | `rules`, `core` |
| `view` | Camera, HUD, effects, and turning maps into things to draw | `view`, `rules`, `interface`, `core` |
| `backend` | Anything that implements an interface | `interface`, `core` |
| `program` | Executables, which choose the modules | everything except `program` |

`crates/modules/tests/layers.rs` checks this and fails for a crate without a layer. Dev-dependencies are not checked.

To let programs include the crate, implement `modules::Module` and add it to their `MODULES`; the documentation of `crates/modules` has an example. `crates/isotope_game/tests/test_program.rs` runs the game on another list, without a screen or network.

In `register`, call `Registry::provide` for something that a program has only one of, such as the physics, and `Registry::slot` for a list that several modules add to, such as the renderers. Its type comes from the crate with the interface.

## Add an entity type

In a module's `register`, call `registry.slot::<world::EntityTypes>().register(...)` with a `world::EntityType`: its name, its properties with their defaults, and its logic. `crates/mechanisms` has doors, lifts, trains, buttons and triggers. Maps can use it at once. `crates/game_server/tests/entities.rs` has a complete example, from the text of a map to a running server.

Logic runs on the server at every tick, oldest entity first. Keep its state in properties, not in the closure.

An entity that has shapes in the map also has a `world::Body`. Set its `motion` to move it; the server then carries and pushes players, and clients see it. Removing the entity removes its shapes.

By default, clients know nothing else of an entity. `shares` marks a property that they get to know if the entity has a name; view scripts read it with `shared_value`, and Rust with `Session::shared`. Share only what every player may know, because their programs can show it.

Declare names of other entities with `links` and start them with `World::activate_linked`; types that react call `activatable`. `compile-map` then reports broken links by itself.

To react to the use key, ask `World::take_press` and `World::take_release` in the logic. The server only reports what a player can reach. Let maps choose with a property called `use`, as doors do.

Every type, property and choice of the engine needs a description. After a change to one, or to a statement of maps, `UPDATE_DOCS=1 cargo test -p isotope_editor --test references` writes the lists of [entity types](docs/entity-types.md) and [map statements](docs/map-statements.md).

## Add a renderer

1. Create a crate that implements `render_api::Renderer` and has a module that adds it to `render_api::Renderers`.
2. Add the module, behind a Cargo feature, to `MODULES` in `crates/isotope_editor/src/lib.rs` and `crates/isotope_game/src/lib.rs`.
3. Pass `crates/isotope_editor/tests/backends.rs`, which compares it with `soft`.

## Add a panel to the editor

1. Create a crate in the layer `view` that implements `editor_api::Panel`, and has a module that adds it to `editor_api::Panels`. Keep it apart from what games contain, because it brings egui with it.
2. Add the module to `MODULES` in `crates/isotope_editor/src/lib.rs`.

A panel draws with egui and sees the open project and map. To change anything, it asks for a [command](docs/commands.md#add-a-command) by name. `Open::library` has the materials and models of the project with small pictures, and `editor_api::ChosenTexture` in the registry is the texture that tools use; `crates/asset_browser` shows both, with sounds, music and what is unused or missing. `editor_api::choose_material` is a button that chooses a material by its picture, and `choose_model` one for models; use them wherever people choose one. `editor_api::fields::Table` shows values with the right control for each, from a `world::Property`; use it instead of fields of your own. `Open::files` has the other texts of the project, and pictures of its menus; `crates/project_texts` changes them. `Panel::answer` gets what a command answered. A panel that shows files has `Panel::open_file`, and one that lists entities can select one with `Panel::take_entity`. `crates/isotope_editor/tests/panels.rs` has a complete example, also of what follows.

## Color another language in the editor

In a module's `register`, call `registry.slot::<highlight_api::Highlighters>().register(...)` with a `Highlighter`: the ending of its files, and a function that finds the comments, texts, numbers, keywords and names in a text. It runs after every key that someone presses, on half-written texts too, so read the text once and never panic. `crates/highlight_toml` is an example, in the layer `backend`. Add the module to `MODULES` in `crates/isotope_editor/src/lib.rs`, and to `run` in `crates/fuzz/src/targets/colors.rs`.

## Add a menu entry or a tool to the editor

Make a crate as for a panel, and add to other lists in `register`:

- A `MenuEntry` to `editor_api::MenuEntries`: the title of its menu, its name, its tooltip, and a function that returns the command to run, with its input. The menus are **File**, **Edit**, **View**, **Play**, **Agents** and **Help**. Another title makes a new menu; use **Modules** where nothing fits.
- An `editor_api::Tool` to `editor_api::Tools`. While people have chosen it in the ribbon, it gets what the left mouse button does in the 3D view, as a ray, and in the 2D views, as a point. It asks for commands, as a panel does, and can draw lines, `handles`, a `gizmo` to move, rotate or scale things, and a `label` in front of the map, show `options` beside the tools and react to the Delete key and, with `key`, to others. `icon` chooses the icon of its button from `editor_api::Icon`, and `group` names the group: an existing one such as **Shapes**, or a new one. `options` adds groups to an `editor_api::Ribbon`: each has a title, and holds large buttons (`RibbonButton`), two `rows` of small controls or a `drop_down`. To add an icon, see [crates/ui_egui/fonts](crates/ui_egui/fonts/README.md). With `takes`, it can also place what people drag from a panel over a view, an `editor_api::Dragged`, whichever tool is chosen. Its `hint` is the tooltip of its button, and its `next_step` is what the bottom of the window says while it is chosen: what to do now, or why the last click did nothing. `crates/shape_tools` and `crates/entity_tools` are real ones.

Every control needs a tooltip with `on_hover_text`, and one that can be gray needs `on_disabled_hover_text` to say why. `crates/isotope_editor/tests/hints.rs` checks the source for this.

## Add a step after the animations

Implement `animations::Adjust`, which changes a pose after its animations, and add an `animations::Adjustment` for it in a module's `register`, with `registry.slot::<assets::Importers>().slot::<animations::Adjustments>().add(...)`. Its `read` gets the values of an [`adjust` entry](docs/models.md#look-where-they-aim-and-stand-on-uneven-ground) and the skeleton, and explains mistakes. Servers ask for poses in the past, so remember nothing and use only what `About` says. Add the module to `MODULES` of all three programs, or hitboxes are not where players see them. `crates/body_poses` is an example.

## Add a function for scripts

Register it in a `script_api::Functions`: a `Function` with its name, documentation, inputs and results, and the logic. Values are checked before the logic gets them. Avoid names that a language already uses, such as `end` or `error`. The list can be exported as JSON, with `serde`, and as Markdown.

Those for scripts on the server are in `crates/game_scripts/src/functions.rs`. Afterwards, `UPDATE_DOCS=1 cargo test -p game_scripts` writes [their documentation](docs/script-functions.md). Those for the view of each player are in `crates/view_scripts/src/functions.rs`, and the same command with `-p view_scripts` writes [theirs](docs/view-functions.md). Those for items that players hold are in `crates/item_scripts/src/functions.rs`, and `-p item_scripts` writes [theirs](docs/item-functions.md). After a change to any of them, `UPDATE_DOCS=1 cargo test -p isotope_editor definitions` writes the [definitions for code editors](docs/isotope.d.luau).

## Add a scripting language

1. Create a crate `script_<language>` in the layer `backend` that implements `script_api::Language`, and has a module that adds it to `script_api::Languages`. `crates/script_luau` is the real one, and `crates/script_toy` a small example, only for tests.
2. Write the `Scripts` of `crates/script_checks` in that language, and pass `check` with them. Test what is special about the language in its own crate, above all its ways out of the sandbox.
3. Give its files [colors in the editor](#color-another-language-in-the-editor), from the same crate, so that both can be replaced together.
4. Add the crate to `LANGUAGES` in `crates/modules/tests/languages.rs`. No other crate may name the language, except a program in its list of modules.
5. Add a [fuzz target](docs/fuzzing.md) for `load`.

Scripts from servers run in [a restricted process](docs/multiplayer-security.md#scripts-from-a-server), which every language gets by itself. There it can start threads, but not open files. Add its `Scripts` to `crates/script_process/tests/restricted.rs`. A program that has `script_process` in its modules must call `script_process::serve` first in `main`.
