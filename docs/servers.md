# Servers

`isotope-server` lets others play a [project](projects.md) together over a network. An [exported server](export.md) does the same for one game. [Security of multiplayer games](multiplayer-security.md) explains what protects the server and its players.

## Settings

Options on the command line are enough for a quick game, and `isotope-server --help` lists them. For a server that runs for longer, write a file and name it:

    isotope-server --settings server.toml

It is [TOML](https://toml.io), and everything in it is optional:

```toml
name = "Friday night"
password = "open sesame"
players = 12
players-per-address = 3
listen = "0.0.0.0:27501"
project = "my-game"
maps = ["maps/hill.map", "maps/race.map"]
downloads = 500
cheats = true
key-folder = "keys"

[administration]
password = "a much longer secret"

[rules]
round-minutes = 15
friendly-fire = false
greeting = "Welcome!"
```

| Key | What it does | Without it | Option |
|---|---|---|---|
| `name` | What people call the server: one line of up to 64 bytes | no name | |
| `password` | Only who knows it can join. 1 to 64 bytes | everyone can join | |
| `players` | How many can play at the same time, 1 to 32 | 16 | `--players` |
| `players-per-address` | How many of them can come from one address. People in one house often share theirs. | half of `players`, and at least 4 | `--players-per-address` |
| `listen` | The address and the port where the server waits for players. `0.0.0.0` stands for all addresses of the computer. | `0.0.0.0:27500` | `--listen` |
| `project` | The folder of the game. Not for an exported server, which has its game in it. | the map that is built in | `--project` |
| `maps` | The maps to play. The first one starts, or the one that `--map` names. All must exist. | the one that the game opens first | |
| `downloads` | How many kB per second the server sends at most to players who [download the project](multiplayer-security.md#downloads). 0 offers nothing. Not for an exported server. | 1000 | `--downloads` |
| `cheats` | `true` lets every player [cheat](multiplayer-security.md#cheats) | `false` | `--cheats` |
| `key-folder` | Where the server's key is, in `server.key` | your own folder for Isotope, or for the exported game | `--key-folder` |
| `password` under `[administration]` | Whoever knows it can run the server from elsewhere. 8 to 64 bytes | nobody can | |
| `[rules]` | [Rules](#rules) of the game | the game decides | |

An option on the command line wins over the file. `project` and `key-folder` start at the folder of the file, so the server finds them wherever you start it from.

The server doesn't start with a mistake in the file. It names the line and says what belongs there. It reads the file only once, so restart it after a change.

Passwords have no option, because other users of the computer can see the command line of every program. Keep the file to yourself too. On Linux and macOS, the server warns if others can read the passwords in it:

    chmod 600 server.toml

## Rules

`[rules]` is for what you may choose about the game, such as how long a round takes. The engine knows none of these rules: each game has its own, and its author says which. A name has up to 32 small letters, digits, `-` and `_`. A value is a number, `true`, `false` or a text of up to 256 bytes, and there can be 256 rules.

If you make a game, ask for a rule in a [script](scripts.md) with [`server_rule`](script-functions.md#server_rule), and say what happens without it:

```luau
local minutes = server_rule("round-minutes") or 10
```

It gives nothing if the owner of the server didn't set the rule, and always when someone plays alone. With `or`, `false` would count as nothing too, so compare a rule that can be `false` with `nil`:

```luau
local friendly_fire = server_rule("friendly-fire")
if friendly_fire == nil then
	friendly_fire = true
end
```

Ask inside a function such as `started`, because there are no rules yet while the script loads. A script that gets something it didn't expect, such as a text instead of a number, should use its own value. Rules belong to the server, so they are not in [saved games](saves.md).
