# Connect a coding agent

A coding agent on your computer can use the Isotope Editor's [commands](commands.md) while it works on your project: compile maps, play them and look at screenshots. It connects through [MCP](https://modelcontextprotocol.io), which most coding agents understand.

The connection is off until you turn it on.

## Turn it on

    isotope-editor --mcp my-game

This opens the project in the folder `my-game`. Add `--workspace FOLDER` before it if you are not in the folder that holds your projects. The program shows an address and a secret, and the command that connects Claude Code. Run that in another terminal, in the folder where you use Claude Code: it remembers connections for each folder.

Other agents have a settings file, usually with a part like this:

    {
      "mcpServers": {
        "isotope": {
          "type": "http",
          "url": "http://127.0.0.1:PORT/mcp",
          "headers": { "Authorization": "Bearer SECRET" }
        }
      }
    }

You can also tick **Agents**, **Let agents connect** in [the window of the editor](editor.md). The terminal where you started it then shows the same text, and the window shows every change that an agent makes.

Press Ctrl+C to turn it off, or untick the box. The next time, the address and the secret are new, so connect the agent again. In Claude Code, run `claude mcp remove isotope` first.

With `--json`, the program prints the address and secret as one line of JSON instead: `{"url":"…","secret":"…"}`.

## What an agent can do

- Every command is a tool with the same name, inputs and results. `--mcp` can't be one, so an agent can't turn it on or open another project this way.
- It can build and change maps: `show-guide`, `list-entity-types`, `list-materials` and `list-assets` say what a map can have, `read-map` and `edit-map` [change it](commands.md#change-a-map), and `undo-map` takes that back, also if you call it yourself.
- It can place [models](maps.md#models): `list-assets` with the kind `model` says how large each is, a line such as `model chair at 1 2 0` places one, and `compile-map` lists those whose file is missing, with their lines.
- It can [ask what is in a map](commands.md#ask-what-is-in-a-map) without calculating anything: `list-things` finds things by what they are, with their size and their links, and `find-in-map` says what is at a point, along a line or in a box, and whether a player fits there.
- It can [change things by name](commands.md#change-things-by-name) with `change-things`: "make the door `hall` half a metre wider" needs no line numbers and no corners. It uses the same code as the tools of the window, so both give the same map.
- It can [draw and bend paths, and lay rails, roads or tunnels along them](commands.md#change-a-path), also with `change-things`. Its `put_on` puts [trains and their stops](maps.md#trains-on-paths) on a path, and `compile-map` says where a train would go through a wall.
- It can [try an edit of a map](commands.md#change-a-map) with `only_try`, also with `change-things`, which says what would change and which problems that would cause or solve, and writes nothing.
- It can test a map: `run-game` [walks to the places](commands.md#moves) that it names, and says where the player got, and [which entities](commands.md#what-happened-in-a-game) were activated, moved, broke, failed or were removed, what their scripts wrote with `log`, and when.
- It can find out why a map is slow: [`measure-game`](commands.md#where-the-time-goes) plays it and says how long each module needs for a frame.
- It can find out how a map plays on a [bad connection](commands.md#a-bad-connection): `measure-game` with `delay` and `loss` simulates one, and says how much the map sends and how often the server corrects the player.
- It can do the same with menus, controls, settings, translations, scripts, materials and `isotope.toml`: [`read-file`, `write-file`, `edit-file` and `undo-file`](commands.md#change-menus-settings-and-scripts). `screenshot-menu` shows it what a menu looks like, and [`try-menu`](commands.md#press-buttons-in-menus) presses its buttons, such as to check that **Play** starts the game. `list-scripts` says which scripts a map uses.
- It can [rename, copy and delete](commands.md#rename-copy-and-delete) maps, groups and these files. What names a renamed file in `isotope.toml` and the menus follows. Deleting needs your permission.
- It can translate a game: [`list-texts`](translations.md#find-what-is-missing) says what is missing.
- Screenshots come back as images, each after the name of its file and in the order of the result. They are also saved in the project.
- `list-materials` with `pictures`, such as `["crate", "tiles"]`, shows it up to 16 materials as small pictures, each after its name. Squares are behind what is see-through.
- It can see [what you see](#show-an-agent-what-you-mean) in the window of the editor, and [show you something](#let-an-agent-show-you-something) there.
- Errors name the file, the line and the fix, as on the command line.
- `import-models` makes models from Blender files with the Blender on your computer. It needs no permission: scripts in the files never run, and only models that it made itself are replaced.
- Commands run one at a time.

Commands reach only the open project. Everything else is refused, also through `..` or a link: other projects, new projects, and pictures outside the project's folder. The engine's own maps can be used too, because they are built into the program.

A command that can't be undone runs only if you [allow it](#allow-or-refuse-a-command). `delete-file` always needs it, and `remove-package` if something still uses the package. Commands of modules can need it too.

These limits hold for this connection. Many agents can also run programs and change files by themselves; what they may do there is up to the agent's own settings.

## Show an agent what you mean

If you connected the agent in [the window of the editor](editor.md), fly to a place and say "make this wall higher" or "put a lamp here". With `show-view`, the agent gets a picture of the 3D view as it is on your screen, and the same facts as text:

- the project, the map and its revision
- where the camera is and where it looks, which `screenshot` takes as `position`, `facing` and `pitch`
- everything that you selected, with what you selected last at the end: at most 100 things, and how many there are
- what is in the middle of the picture, and what is under the mouse pointer, also with the point and its distance
- for each thing its kind, its line in the map, and the type and name of its entity
- whether the picture shows the newest version of the map, and whether its light is final

The surest way to say what you mean is to [select it](editor.md), or to have it in the middle: the pointer moves away when you go and write to the agent. With `with_2d_views`, the picture also has the 2D views, if they are on.

The picture has what is drawn over the map, such as the selection. It never has panels, menus, questions, other windows or the rest of the screen. An agent sees nothing once **Let agents connect** is off, and nothing through `--mcp`, which has no window. The picture also works while another window covers the editor. If the window can't draw, or is too small to show the map, the agent gets an error that says so.

## Let an agent show you something

An agent that is connected in the window can also point at things there. Ask "which door do you mean?", and it can use `show-in-view` to:

- select things, by their lines with the revision of the map, or entities by their names
- move the camera to them, or to an exact `position`, `facing` and `pitch`. With `look` as `false`, the camera stays.
- say something in up to 200 characters, such as "this wall", which appears beside what it selected last

What an agent shows has yellow outlines, and a yellow line at the bottom of the window says that an agent did it, with its words. Both go when you click or press a key. What was selected stays so. Characters that can't be seen, or that change the order of letters, are shown as codes.

It changes no map and no file, so it needs no permission. It also never interrupts you: the agent gets an error while you fly, drag something, write in a field, have a menu open or are asked a question, and can show something at most once a second. It can't open another map either, and is told which one you have open.

To stop this, untick **Agents**, **Let agents select and move the view**. It is ticked at first. Agents can still see the view then.

## Allow or refuse a command

When an agent calls a command that can't be undone, the program asks you first. It says what the command does, and shows what the agent wrote as its input: at most 8 inputs with 160 characters each, and how much is missing. If something is missing, refuse unless you know what it is.

- **In the window of the editor**, the question appears near the bottom, in front of everything else. Click **Allow** or **Refuse**. The buttons only work after a moment, so that you don't hit them while you click something else. If you come from another program, the first click only brings the window back. No key allows anything.
- **In the terminal** where you started `--mcp`, write the word with the number that it shows, such as `yes 1`, and press Enter. Enter alone does nothing, and any other text refuses. What an agent wrote starts with `|`.

The agent gets your answer, which counts for that one call only. If the reason for the question has changed meanwhile, for example because more maps now use a package, the program asks you again. These also mean no: 50 seconds without an answer, a closed window, an agent that cancels its call, and a program that has no terminal, such as one that an agent or a script started.

There is one question at a time. Other commands go on meanwhile, but another one that needs your permission is refused at once. After a question that you did not allow, 5 seconds pass before there can be another. If an agent keeps asking, turn the connection off.

## Safety

| Danger | Protection |
|---|---|
| Other computers | It listens only on 127.0.0.1. |
| Other programs and people on this computer | Each session has a new random secret of 256 bits. It is shown to you and never written to a log. The command for Claude Code contains it, though: your terminal may keep it in its history, and other people who use this computer at that moment could see it in the list of running programs. |
| Web pages you have open | Requests with an `Origin`, which browsers add, are refused. So are those for any other `Host` than the address shown, which stops pages that point their own name at your computer. No answer allows a page to read it. |
| Floods and stalled connections | At most 16 connections, 16 KiB of headers and about 1 MiB of input. A request must arrive within 10 seconds. The log gets the number of refused requests for each reason, at most once a minute, and nothing that they contain. |
| Commands that take long | The agent gets an error after 5 minutes. A command that has started still finishes, because it can't be interrupted. One that still waits for its turn is dropped when its agent closes the connection. `import-models` starts no other file after 4 minutes, and says which are left. Blender gets at most 5 minutes for one file. |
| An agent that allows its own commands | The answer never comes through the connection, so nothing an agent sends there can give it. In the question, control characters and those that change the order of letters are shown as codes. |
| Commands that crash | The agent gets an error, and the connection keeps working. The next command starts from what is on disk, because nothing that the crash left in memory is used again. |

Whoever has the secret can use the connection until you turn it off. Don't put it in a file that you share, such as one in Git.

## For developers

`Server::answer_next` in the crate `mcp` gives each question to the program, which shows it and answers it later. Dropping a `Question` means that there is nobody to ask. In `crates/isotope_editor/src`, `window/question.rs` asks in the window, and `terminal.rs` in the terminal. When the person has answered, the same request is read again, with their permission beside it if the command still gives the same reason.

The crate `mcp` implements version 2026-07-28 of the [specification](https://modelcontextprotocol.io/specification/2026-07-28), and the handshake of 2025-11-25 and 2025-06-18 for older agents. It offers tools and nothing else. Each request gets one JSON answer; there are no streams, because nothing is sent later.

It has no connection over standard input and output, where the agent starts the program itself. Then the agent would turn it on and not you, and it could not use what you have open. An agent that may start programs can use the [command line](commands.md) directly.

To let agents see the pictures that a command makes, add them to `commands::Pictures` if that is in the context, in the order of the result.

Agents of the window run on a thread of their own. `view.rs` in `crates/isotope_editor/src` has the command `show-view`, which sends the window a request and waits for a few seconds. The window answers in its next frame, with `window/seen.rs`. `point.rs` has `show-in-view`, which works the same way with `window/pointing.rs`. It waits until the window has read the newest version of the map.
