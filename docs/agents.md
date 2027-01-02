# Connect a coding agent

A coding agent on your computer can use the Isotope Editor's [commands](commands.md) while it works on your project: compile maps, play them and look at screenshots. It connects through [MCP](https://modelcontextprotocol.io), which most coding agents understand.

You connect it once, and it finds every project that you open.

## Connect it once

In [the window of the editor](editor.md), click **Agents**, **Connect Claude Code**. This command does the same in a terminal:

    isotope-editor connect-claude-code

Or tell Claude Code yourself, with the full path of the editor:

    claude mcp add --scope user isotope -- /path/to/isotope-editor --agent

Then start a new session of Claude Code.

For another agent, click **Agents**, **Copy settings for other agents**, and paste them into its settings file. `isotope-editor show-agent-setup` shows the same. They usually look like this:

    {
      "mcpServers": {
        "isotope": {
          "command": "/path/to/isotope-editor",
          "args": ["--agent"]
        }
      }
    }

Do this again only if the program moves to another folder.

The agent starts `isotope-editor --agent` by itself, once for each session, and ends it too. This helper finds the window of the editor and passes on what the agent asks for. If you replace the program, such as by building it again:

- A session that is running keeps its old list of tools until you start a new one.
- On Windows, the file of the program can't be replaced while a helper runs. End the sessions of your agents first.

### If you connected one before

Older versions of the editor had you connect Claude Code in each folder. Such a connection still wins in its folder, and its address no longer works. Remove it there:

    claude mcp remove --scope local isotope

## Let agents into a project

Tick **Agents**, **Let agents connect** in the window, once for each project. **Connect Claude Code** ticks it for the open one. The editor remembers your choice in your own folder, not in the project, so a project from someone else can't let agents in.

The top right of the window says who is connected, such as "Claude Code is connected." With several agents, point at it to read their names. The window shows every change that an agent makes.

To keep agents out of the project, untick the box. That also counts the next time, and while the window is closed or another one has the same project open.

## Which project it works on

An agent that you start in the folder of a project, or in a folder inside it, works on that one. Elsewhere, it works on the project that is open in the window. With several windows:

- Those with a project below the agent's folder come first.
- If there are still several, it stays with the one that it worked on last. If it has none of these, it has to choose.

If no window lets it in, it stays with its last project, or takes the only one that it finds up to two folders below its own. If there are several, it has to choose.

Say which project you mean to change this. With `choose-project`, the agent sees which ones there are and chooses one, and then stays there even if you open another.

A command never runs in another project than the agent was told about. If you open another one and it follows you, its next call does nothing and says where it works now.

### Without a window

If no window has the project open, the agent works on it without one. Then `show-view` and `show-in-view` don't work, and nothing can be deleted, because nobody is there to [allow it](#allow-or-refuse-a-command). Once you open the project, the agent goes on in the window.

It stays out if you unticked **Let agents connect** for that project. If you never chose, it can work there without a window, but not while a window has the project open.

## Agents that can only use HTTP

Some agents can't start a program. For them, run this in a terminal:

    isotope-editor --mcp my-game

It lets agents into the project in the folder `my-game`, without a window. Add `--workspace FOLDER` before it if you are not in the folder that holds your projects. It shows an address and a secret for the settings of the agent:

    {
      "mcpServers": {
        "isotope": {
          "type": "http",
          "url": "http://127.0.0.1:PORT/mcp",
          "headers": { "Authorization": "Bearer SECRET" }
        }
      }
    }

Press Ctrl+C to turn it off. The next time, both are new, so change the settings again. With `--json`, the program prints them as one line of JSON instead: `{"url":"…","secret":"…"}`.

## What an agent can do

- Every command is a tool with the same name, inputs and results. `--mcp` and `--agent` can't be one, and neither can `connect-claude-code`, `show-agent-setup` and the commands that open a game for you. `choose-project` is there only for agents that you [connected once](#connect-it-once).
- It can build and change maps: `show-guide`, `list-entity-types`, `list-materials` and `list-assets` say what a map can have, `read-map` and `edit-map` [change it](commands.md#change-a-map), and `undo-map` takes that back, also if you call it yourself.
- It can place [models](maps.md#models): `list-assets` with the kind `model` says how large each is, a line such as `model chair at 1 2 0` places one, and `compile-map` lists those whose file is missing, with their lines.
- It can [ask what is in a map](commands.md#ask-what-is-in-a-map) without calculating anything: `list-things` finds things by what they are, with their size and their links, and `find-in-map` says what is at a point, along a line or in a box, and whether a player fits there.
- It can [change things by name](commands.md#change-things-by-name) with `change-things`: "make the door `hall` half a metre wider" needs no line numbers and no corners. It uses the same code as the tools of the window, so both give the same map.
- It can [draw and bend paths, and lay rails, roads or tunnels along them](commands.md#change-a-path), also with `change-things`. Its `put_on` puts [trains and their stops](maps.md#trains-on-paths) on a path, and `compile-map` says where a train would go through a wall.
- It can [try an edit of a map](commands.md#change-a-map) with `only_try`, also with `change-things`, which says what would change and which problems that would cause or solve, and writes nothing.
- It can test a map: `run-game` [walks to the places](commands.md#moves) that it names, and says where the player got, and [which entities](commands.md#what-happened-in-a-game) were activated, moved, broke, failed or were removed, what their scripts wrote with `log`, and when.
- It can test what takes [several players](commands.md#test-with-several-players), such as a door that stays open while somebody stands on a plate: each of up to 8 players has moves of their own and can wait for the others. The result lists what didn't go as planned, and `screenshot` shows what each of them sees.
- It can find out why a map is slow: [`measure-game`](commands.md#where-the-time-goes) plays it and says how long each module needs for a frame.
- It can find out how a map plays on a [bad connection](commands.md#a-bad-connection): `measure-game` with `delay` and `loss` simulates one, and says how much the map sends and how often the server corrects the player.
- It can do the same with menus, controls, settings, translations, scripts, materials and `isotope.toml`: [`read-file`, `write-file`, `edit-file` and `undo-file`](commands.md#change-menus-settings-and-scripts). `screenshot-menu` shows it what a menu looks like, and [`try-menu`](commands.md#press-buttons-in-menus) presses its buttons, such as to check that **Play** starts the game. `list-scripts` says which scripts a map uses.
- It can [rename, copy and delete](commands.md#rename-copy-and-delete) maps, groups and these files. What names a renamed file in `isotope.toml` and the menus follows. Deleting needs your permission.
- It can translate a game: [`list-texts`](translations.md#find-what-is-missing) says what is missing.
- Screenshots come back as images, each after its name and in the order of the result. With an `output`, they are also saved in the project, in a new folder if it names one. Without, no file is left behind, and the picture is called `picture`, or `also[0].picture` for the first of `also`. `size` makes them smaller, and `menu` shows a [menu open over the game](commands.md#pictures-of-a-game-that-plays).
- `list-materials` with `pictures`, such as `["crate", "tiles"]`, shows it up to 16 materials as small pictures, each after its name. Squares are behind what is see-through.
- It can see [what you see](#show-an-agent-what-you-mean) in the window of the editor, and [show you something](#let-an-agent-show-you-something) there.
- Errors name the file, the line and the fix, as on the command line.
- Several agents can work in one project. `write-files` writes a menu and its scripts in one call, all or none. `import-models` without `model` skips Blender files that changed in the last 5 seconds, so one agent does not import what another is still saving. `delete-file` removes the pictures that `screenshot` left, if you allow it.
- `import-models` makes models from Blender files with the Blender on your computer. It needs no permission: scripts in the files never run, and only models that it made itself are replaced.
- Commands run one at a time.

Commands reach only [the project that the agent works on](#which-project-it-works-on). Everything else is refused, also through `..` or a link: other projects, new projects, and pictures outside the project's folder. The only exception is [`copy-from-project`](commands.md#copy-from-another-project), which copies files out of another project in the same folder into this one. It never changes that project, follows no links in it, and leaves there [what is never copied](commands.md#copy-from-another-project): its logs, names that start with a dot, and the key, bans and settings of its server. The engine's own maps can be used too, because they are built into the program.

A command that can't be undone runs only if you [allow it](#allow-or-refuse-a-command). `delete-file` always needs it, and `remove-package` if something still uses the package. Commands of modules can need it too.

These limits hold for this connection. Many agents can also run programs and change files by themselves; what they may do there is up to the agent's own settings.

## Show an agent what you mean

If the project is open in [the window of the editor](editor.md), fly to a place and say "make this wall higher" or "put a lamp here". With `show-view`, the agent gets a picture of the 3D view as it is on your screen, and the same facts as text:

- the project, the map and its revision
- where the camera is and where it looks, which `screenshot` takes as `position`, `facing` and `pitch`
- everything that you selected, with what you selected last at the end: at most 100 things, and how many there are
- what is in the middle of the picture, and what is under the mouse pointer, also with the point and its distance
- for each thing its kind, its line in the map, and the type and name of its entity
- whether the picture shows the newest version of the map, and whether its light is final

The surest way to say what you mean is to [select it](editor.md), or to have it in the middle: the pointer moves away when you go and write to the agent. With `with_2d_views`, the picture also has the 2D views, if they are on.

The picture has what is drawn over the map, such as the selection. It never has panels, menus, questions, other windows or the rest of the screen. An agent sees nothing once **Let agents connect** is off, and nothing where there is no window, as with `--mcp`. The picture also works while another window covers the editor. If the window can't draw, or is too small to show the map, the agent gets an error that says so.

## Let an agent show you something

An agent that works in the window can also point at things there. Ask "which door do you mean?", and it can use `show-in-view` to:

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

The agent gets your answer, which counts for that one call only. If the reason for the question has changed meanwhile, for example because more maps now use a package, the program asks you again. These also mean no: 50 seconds without an answer, a closed window, an agent that cancels its call, and a program that nobody can answer: a helper that works [without a window](#without-a-window), or `--mcp` without a terminal.

There is one question at a time. Other commands go on meanwhile, but another one that needs your permission is refused at once. After a question that you did not allow, 5 seconds pass before there can be another. If an agent keeps asking, turn the connection off.

## Safety

| Danger | Protection |
|---|---|
| Other computers | It listens only on 127.0.0.1. |
| Other people on this computer | Each time that agents are let in, there is a new random secret of 256 bits. The window writes it with its address to a file in the folder `agents`, beside [the logs](commands.md#logs-and-crash-reports), for the helpers of your agents. On Linux and macOS, only your account can read it; on Windows, the rights of your own folder protect it. The file goes when the window closes, and after a crash, the next helper removes it. It is useless by then, because the next secret is another one. |
| Other programs that you run | They can read that file, and so use the connection, as they can read and change the project itself. |
| The secret of `--mcp` | It is shown in the terminal and never written to a file or a log. If you write it into the command of an agent, though, your terminal may keep it in its history, and other people who use this computer at that moment could see it in the list of running programs. |
| Web pages you have open | Requests with an `Origin`, which browsers add, are refused. So are those for any other `Host` than the address shown, which stops pages that point their own name at your computer. No answer allows a page to read it. |
| Floods and stalled connections | At most 16 connections, and 16 more that only say which agents are there. At most 16 KiB of headers and about 1 MiB of input. A request must arrive within 10 seconds. The log gets the number of refused requests for each reason, at most once a minute, and nothing that they contain. |
| A flood from the agent to its helper | A message has at most about 1 MiB, and at most 8 calls wait at once. More are refused, and the helper goes on. |
| Commands that take long | The agent gets an error after 5 minutes. A command that has started still finishes, because it can't be interrupted. One that still waits for its turn is dropped when its agent cancels it or closes the connection. `import-models` starts no other file after 4 minutes, and says which are left. Blender gets at most 5 minutes for one file. |
| An agent that allows its own commands | The answer never comes through the connection, so nothing an agent sends there can give it. In the question, control characters and those that change the order of letters are shown as codes. |
| Commands that crash | The agent gets an error, and the connection keeps working. The next command starts from what is on disk, because nothing that the crash left in memory is used again. |

Whoever has a secret can use its connection until you turn it off. Don't put one in a file that you share, such as one in Git. The settings with `--agent` contain no secret.

## For developers

`Server::answer_next` in the crate `mcp` gives each question to the program, which shows it and answers it later. Dropping a `Question` means that there is nobody to ask. In `crates/isotope_editor/src`, `window/question.rs` asks in the window, and `terminal.rs` in the terminal. When the person has answered, the same request is read again, with their permission beside it if the command still gives the same reason.

The crate `mcp` implements version 2026-07-28 of the [specification](https://modelcontextprotocol.io/specification/2026-07-28), and the handshake of 2025-11-25 and 2025-06-18 for older agents. It offers tools and nothing else. Each request gets one JSON answer; there are no streams, because nothing is sent later.

The server listens over HTTP only. `--agent` is a second process, because an agent starts its own program for each session, while the project is open in yours. It speaks the same protocol over standard input and output, one line of JSON for each message, and passes calls on over HTTP. In the crate `mcp`, `stdio.rs` reads and writes these lines, `client.rs` calls the server, and `presence.rs` knows which agents are there.

The rest is in `crates/isotope_editor/src/agents`. `helper.rs` is the program that an agent starts. `announce.rs` has the files with which windows say that they are there, and `choose.rs` the rules for which project an agent works on. `place.rs` uses both to say where a call goes, tells the agent when that changes, and starts a server inside the helper if there is no window. `remembered.rs` keeps the choice for each project, and `setup.rs` has the commands that connect an agent. `window/agents.rs` is the part of the window.

To let agents see the pictures that a command makes, add them to `commands::Pictures` if that is in the context, in the order of the result.

Agents of the window run on a thread of their own. `view.rs` in `crates/isotope_editor/src` has the command `show-view`, which sends the window a request and waits for a few seconds. The window answers in its next frame, with `window/seen.rs`. `point.rs` has `show-in-view`, which works the same way with `window/pointing.rs`. It waits until the window has read the newest version of the map.
