# Console

People type commands into it while the game runs, and read the log there. The game that `isotope-game` runs has it, and so does a map that you play from the editor. An exported game has it only [if its developer wants that](#in-an-exported-game).

![](screenshots/console.png)

## Open it

Press the key left of 1, whatever your keyboard has there. The same key closes the console, and so does Escape. Where that key types a letter, a digit or a quote, it closes the console only while the line is empty.

If the [controls](controls.md) of the game use this key, it does what they say. Any game can also open the console in its own way, with the request `show console` for a [key](controls.md) or a [button of a menu](menus.md#what-buttons-do):

    [console]
    label = "Open the console"
    keys = ["F2"]
    request = "show console"

While the console is open, it gets all keys. The game goes on behind it, unless an open menu pauses it.

## Type a command

A command has a name and then its inputs: `set volume 0.5`. Put a text with spaces in double quotes. You can also name the inputs, in any order: `set value=0.5 name=volume`.

- **Tab** completes the word, and the line above shows what fits.
- **Up and Down** bring back what you typed before.
- **Page Up, Page Down and the mouse wheel** go through older messages.
- **`help`** lists all commands, and `help set` explains one.

| Command | What it does |
|---|---|
| `status` | Says which map is open, what the server is called, where the player is, and whether cheats are allowed |
| `settings`, `set`, `reset-settings`, `keep-settings` | Show and change [settings](settings.md) |
| `play`, `join`, `leave`, `quit` | Start and end games |
| `save`, `load`, `delete` | For saved games |
| `open`, `back`, `close` | For the menus of the game |
| `press`, `reset-controls` | For the [actions](controls.md) of the game |
| `network` | Says how good the connection is, and [what the traffic is for](#the-connection) |
| `simulate-network` | Makes your own connection [worse](#the-connection), to test with |
| `show-performance` | Opens the [performance view](performance-view.md), or closes it |
| `show-network` | Opens the [network view](network-view.md), or closes it |
| `show-shapes`, `shapes` | Show what is invisible, such as [collision and triggers](debug-shapes.md), and list what there is to show |
| `go-to`, `activate` | [Cheats](#cheats): put the player somewhere, or start something in the map, such as a door |
| `log`, `clear`, `help` | For the console itself |

Only you can run commands. Servers, other players and scripts can't, and nothing that they write is ever taken for one.

## Read the log

The console shows the same messages as the [log file](commands.md#logs-and-crash-reports). `log` chooses which, also of those that came before:

    log warn               # only warnings and errors
    log debug net          # everything with "net" in it
    log off

It starts with `log info`. The newest 2000 lines stay.

## The connection

`network` tells problems of the connection from those of the engine. It shows how long packets take to the server and back, how many get lost each way, how much traffic there is, and how often the server corrected where the player is. Below that is what the traffic to the player is for, by type of entity, with the largest part first. The numbers are of the last 5 seconds, and of the last 10 for lost packets.

`simulate-network DELAY LOSS` shows how the game feels on a bad connection, also when you play alone:

    simulate-network 150 5      # 150 ms longer there and back, and 5 % lost each way
    simulate-network 0 0        # as good as before; without inputs, it does the same

- The delay can be up to 1000 milliseconds, and the loss up to 50 percent. Both come on top of what the connection does by itself.
- The game handles packets once in each frame, so they can take up to a frame longer each way.
- It starts at once, and stays in later games and maps until you end it or close the program. Downloads from a server stay as fast as they are.
- It is no cheat, so it works on every server. It only makes your own connection worse, which every player could do anyway, and the server treats you like anyone with such a connection.

To give several players a bad connection, use [`play-map`](commands.md#several-players).

## Cheats

`go-to` and `activate` do what the rules of a game don't allow, so the server decides about them. Whoever plays alone has their own server, which allows them, except in an exported game without `cheats`. Others need a server that was started with `--cheats`. [Multiplayer security](multiplayer-security.md#cheats) has the details.

`show-shapes` needs the same permission, because it shows what is behind walls.

## In an exported game

Without the table `[console]` in `isotope.toml`, an exported game has no console at all. No key, menu or setting of the player brings it back. With the table, you choose what it has:

    [console]
    messages = false
    commands = ["status", "settings", "set"]
    cheats = false

| Setting | Value | Without it |
|---|---|---|
| `messages` | `false` leaves out the log | `true` |
| `commands` | The only commands that it has, besides `help`, `clear` and `log`. The log warns about a name that no command has. | All of them |
| `cheats` | `true` lets people who play alone cheat | `false` |

The table changes nothing before the export, so that you can always use everything while you build the game.

To leave the code of the console out too, remove `console::ConsoleModule` from the `MODULES` of a program of your own.

## Add a command

A module of the program adds its own to `console::GameCommands`. They are made like [the commands of the editor](commands.md#add-a-command), and can suggest values for Tab. The documentation of `crates/console` has an example.
