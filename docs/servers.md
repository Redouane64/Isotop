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
visible = false
key-folder = "keys"

[administration]
password = "a much longer secret"

[recording]
folder = "recordings"
texts = true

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
| `maps` | The [maps to play](#several-maps). The first one starts, or the one that `--map` names. All must exist. | the one that the game opens first | |
| `downloads` | How many kB per second the server sends at most to players who [download the project](multiplayer-security.md#downloads). 0 offers nothing. Not for an exported server. | 1000 | `--downloads` |
| `cheats` | `true` lets every player [cheat](multiplayer-security.md#cheats) | `false` | `--cheats` |
| `visible` | `false` keeps the server out of the lists of people who look for one. Whoever knows its address can still join. See [what these lists show](multiplayer-security.md#who-asks-without-joining) | `true` | |
| `key-folder` | Where the server's key is, in `server.key`, and its [bans](#bans), in `bans.toml` | your own folder for Isotope, or for the exported game | `--key-folder` |
| `password` under `[administration]` | Whoever knows it can run the server [from elsewhere](#from-elsewhere). 8 to 64 bytes | nobody can | |
| `folder` under `[recording]` | Each map that is played gets a file there, from which [the game can run again](recordings.md). It has no names, texts or addresses of players. | nothing is recorded | `--record` |
| `texts` under `[recording]` | `true` records the names of players and what they write too. Tell them before they play | `false` | `--record-texts` |
| `[rules]` | [Rules](#rules) of the game | the game decides | |

An option on the command line wins over the file. `project`, `key-folder` and the `folder` of recordings start at the folder of the file, so the server finds them wherever you start it from.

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

Ask inside a function such as `started`, because there are no rules yet while the script loads. A script that gets something it didn't expect, such as a text instead of a number, should use its own value. Rules belong to the server, so they are not in [saved games](saves.md). To try a rule without a server, give it to [`run-game`](commands.md#the-chat-the-rules-and-other-maps) with `--rules`.

## Commands

Type commands into the terminal where the server runs, one in each line. The answer comes below it:

    players
    0: Anna, 192.0.2.17, on this map for 12 minutes
    3: Player 2, 198.51.100.4, on this map for 2 minutes 30 seconds
    ban 3 60 shouts all the time
    banned 198.51.100.4 for 1 hour; 1 player had to leave

| Command | What it does |
|---|---|
| `help [COMMAND]` | Lists all commands, or explains one |
| `status` | Shows the name, the map, how many play and how long the server runs |
| `players` | Lists who plays: their number, their name, their address, how long they are on this map, and how long nothing came from them if that is more than 3 seconds |
| `network [PLAYER]` | Shows how good each [connection](#connections) is, or all about the one of the player with this number |
| `kick PLAYER` | Ends the game of the player with this number, who can join again |
| `ban WHO [MINUTES] [REASON]` | Keeps a player's address out, or the address that you write. Forever without minutes |
| `mute PLAYER` | Keeps what the player with this number writes from everyone. See [Mutes](#mutes) |
| `unmute PLAYER` | Lets others read it again |
| `unban ADDRESS` | Lets an address play again |
| `bans` | Lists the addresses that are kept out, how much longer, and why |
| `say TEXT` | Shows a text to everyone for 10 seconds |
| `maps` | Lists the [maps of the server](#several-maps) and marks the present one |
| `change-map MAP` | Goes on with this map, such as `maps/race.map`. With the present one, it starts again |
| `next-map` | Goes on with the next map of the list, and with the first one after the last |
| `rules` | Lists the [rules](#rules) that are set |
| `set-rule NAME VALUE` | Changes a rule until the server stops. The game may look at it only when a map starts |
| `stop` | Tells the players and stops the server, as Ctrl+C does |

The last text of a command needs no quotation marks, so `say see you tomorrow` works. The server runs on without a terminal, as a service does. In the background of one, with `&`, it takes no commands from it, also not after `fg`. With `nohup` in front it goes on when the terminal is closed.

The log says which command ran, whether it worked, and whether it came from elsewhere. It never says with which inputs, because they can be addresses or names.

### Connections

When someone complains that the game stutters, `network` tells whether their connection is the reason. It has one line for each player, and with a number it says more about one:

    network
    0: Anna, delay 48 ms, lost to them 0 %, lost from them 0 %, to them 9.8 kB/s, from them 7.4 kB/s, corrections none
    3: Player 2, delay 210 ms, lost to them 12 %, lost from them 9 %, to them 9.1 kB/s, from them 6.9 kB/s, corrections 1.4 in a second, up to 0.35 m
    network 3
    Delay there and back: 210 ms
    Lost on the way to the player: 12 %
    Lost on the way to the server: 9 %
    Traffic to the player: 9.1 kB/s
    Traffic to the server: 6.9 kB/s
    Corrections by the server: 1.4 in a second, up to 0.35 m
    Traffic to the player is for:
      this player: 5.0 kB/s
      train: 2.9 kB/s
      other players: 1.2 kB/s

- **Delay** is how long packets take to the player and back, with the time that both programs need for them.
- **Lost** packets are counted over the last 10 seconds or so. The traffic and the corrections are the average of the last 5 seconds. If nothing comes from a player any more, the loss stays as it was, and `players` shows how long they have been silent.
- **Traffic** contains everything that the network carries for the game. The list at the end shows which types of entities need the most of it.
- **Corrections** say how often the server put the player somewhere else than their own game did, and how far. Lost packets cause them, and so do others who get in the way.

What gets lost on the way to the player and the corrections are what the player's program says, so a changed program can show anything there.

| What you see | What it means |
|---|---|
| One player has a long delay or loses packets, and the others don't | Their connection is bad, or their computer is too slow |
| All players have a long delay or lose packets | The connection of the server is bad or full, or the server is too slow. The log tells which |
| The log has the warning `the server cannot keep up` | The server is too slow: it was more than 10 steps of the game behind, which is a sixth of a second, and skipped them. `late` says how far behind it was. One warning after the computer slept or was very busy means nothing |
| All numbers are good, but a player's game stutters | Their computer is too slow for the pictures |

Shorter delays of the server don't show up in the log. They only make the delay of all players a little longer.

### Bans

A ban keeps out everyone who shares the address, such as a family, and with IPv6 all addresses with the same first half. Whoever gets another address can play again, so a [password](#settings) is better against someone who keeps coming back. The server's own computer can't be banned.

The bans are in `bans.toml`, in the folder of the server's key, and last over a restart. The file has addresses and your reasons in it, which are personal data: on Linux and macOS, only you can read it. Servers with the same folder share it, but one that runs notices the bans of another only when its own change, or when it starts. If the file is damaged, the server doesn't start and names the line.

### Mutes

Nobody gets what a muted player [writes](scripts.md#players-who-write-to-each-other), and nobody tells them so. There are no accounts, so the server goes by the address: a mute stays when the player joins again, and also counts for everyone else who joins from the same address later, such as from the same school. Those who were already playing can still write, and `unmute` helps the others. Mutes last over a change of the map, until the server stops.

## From elsewhere

To run the server without being at its computer, give it a second password, of 8 bytes at least:

```toml
[administration]
password = "a much longer secret"
```

Then the same program sends commands from another computer, over the port of the game:

    isotope-server --administer example.org#FINGERPRINT status
    isotope-server --administer example.org ban 3 60 shouts all the time
    isotope-server --administer example.org

The server logs the fingerprint of its key when it starts. You need it only the first time. After that, the program knows the server, and it never sends the password to one that it doesn't know. Without a command, it asks for one after another. If the server doesn't listen on port 27500, add its port, as in `example.org:27501#FINGERPRINT`.

The program asks for the password. For a script, put it into the first line of a file that only you can read:

    isotope-server --administer example.org --password-file secret.txt say we stop in 5 minutes

It can't be written on the command line, because other users of the computer could see it there.

The exit code only says whether the server answered. It is 0 also if the command had a mistake or did not work, so a script has to read the answer.

- **Wrong passwords are slowed down:** each address has 5 tries at once, and then one in 10 seconds. Until then, even the right one has to wait. The log has a warning for each wrong one, but doesn't say from whom.
- **Whoever knows this password** can do all that is in the table above. They also see the addresses of the players, which are personal data. Give it only to people who may see them.
- **Everything is encrypted,** and no place in the game is needed, so this also works when the server is full.

## Several maps

List the maps in the settings. The server starts with the first, and `next-map` goes to the next:

```toml
maps = ["maps/hill.map", "maps/race.map"]
```

A map can be in the list more than once. The server doesn't change maps by itself, because only the game knows when a round is over. A script can do it with [`change_map`](script-functions.md#change_map), to any map of the project:

```luau
function activated(self)
	change_map("maps/race.map")
end
```

- **Players follow by themselves.** They join again at once, without typing the password a second time.
- **What stays:** the rules, the bans, the mutes, what scripts [keep](script-functions.md#keep), and [what players write to each other](multiplayer-security.md#when-the-map-changes). Everything else on the new map is new, and what players held is gone.
- **The game goes on** while the next map loads, and ends once that one is ready. Our test map takes 2.3 seconds and a very large one more than a minute, almost all of it to find out [which walls hide players](multiplayer-security.md#who-is-told-where-others-are). Other commands work meanwhile. The answer to `change-map` comes when the map is ready, but [from elsewhere](#from-elsewhere) only if that takes less than a minute. What scripts [keep](script-functions.md#keep) after they asked for the map does not go along.
- **A map with a mistake** changes nothing: the game goes on, and the answer or the log says what is wrong. If a script wanted it, the server doesn't try that map again until another one has started.
- **Changes to a map,** its scripts and materials count when it starts again, so `change-map` can show them without a restart. But whoever has to [download the project](multiplayer-security.md#downloads) gets the files from when the server started, so restart it after changing them.

## How players find it

Players on the same network find the server by themselves, in [a menu of the game](menus.md#find-servers) or with:

    isotope-game --find-servers

The game asks all computers of the network at the ports 27500 to 27503 what runs there. If a server is not in the list:

- **It listens on another port,** or on a single address of the computer instead of `0.0.0.0`. Choose a port from 27500 to 27503, or let players write the address.
- **A firewall keeps the question out,** or the answer. Allow the port of the server for UDP on its computer. On the computer of the player, some firewalls on Linux drop all answers to a question that went to everyone. Writing the address works there.
- **The computers are not on the same network.** Many wireless networks for guests keep them apart, and the question never goes through the internet. IPv6 isn't searched either, but works with an address.
- **It plays another game.** Menus show only servers of the same game, unless they say otherwise.
- **It has `visible = false`** in its settings.

Each player's favorites and the last 20 servers where they were are in `servers.toml`, in [the folder of the game](saves.md#where-they-are). These servers are asked wherever they are, so they are in the list also over the internet.

### A list for the internet

There is none yet. To find strangers on the internet, somebody would have to run a service for it. It would need:

- **Entries that expire.** A server reports itself every minute or so, over an encrypted connection, and is gone from the list soon after it stops. The service must ask back at the address, so that nobody can list someone else's.
- **Nothing that must be believed.** The list needs only addresses, each with the fingerprint of the server's key. The game then asks each server itself, as it does now, and the key is checked at joining.
- **Limits** for each address, for the number of servers, and for how often someone asks, as the [server has them](multiplayer-security.md#limits).
- **Consent.** The list makes the address of a server public, which for a server at home is personal data. So it must be off until the owner turns it on, and the operator needs rules for privacy.
- **Someone who looks after it:** hosting, costs, false names, complaints, and what happens to games when the service ends. Each game should be able to name a service of its own, or none.
- **A way through routers at home.** A server behind one can't be reached without opening a port there. A list alone doesn't solve that.

## Run it as a service

A service starts with the computer, needs nobody at the screen, and starts again after a crash. The server works as one without changes: a service has no terminal for commands, so send them [from elsewhere](#from-elsewhere) or from the same computer with `127.0.0.1`.

It ends cleanly when the system asks it to: it tells the players, and keeps nothing open. Bans are on the disk at every change.

### Linux

With systemd, as on most distributions. Give the server a user of its own, so that it can't touch anything else. The program belongs in `/usr/local/bin`, because distributions with SELinux, such as Fedora, may not let services run one from `/srv`:

    sudo useradd --system --create-home --home-dir /srv/isotope --shell /usr/sbin/nologin isotope
    sudo cp isotope-server /usr/local/bin/
    sudo cp -r server.toml my-game /srv/isotope/
    sudo chown -R isotope: /srv/isotope
    sudo chmod 600 /srv/isotope/server.toml

Write this to `/etc/systemd/system/isotope-server.service`:

```ini
[Unit]
Description=Isotope game server
Wants=network-online.target
After=network-online.target

[Service]
User=isotope
ExecStart=/usr/local/bin/isotope-server --settings /srv/isotope/server.toml
Restart=on-failure
RestartSec=5
NoNewPrivileges=yes
ProtectSystem=strict
ReadWritePaths=/srv/isotope

[Install]
WantedBy=multi-user.target
```

Then start it, now and with the computer:

    sudo systemctl daemon-reload
    sudo systemctl enable --now isotope-server

If the computer has a firewall, open the port for UDP: 27500, or the one in `listen`.

| To | Command |
|---|---|
| See what it does | `systemctl status isotope-server` |
| Read the log, with the fingerprint of the key | `journalctl -u isotope-server` |
| Restart it, such as after a change of the settings | `sudo systemctl restart isotope-server` |
| Stop it | `sudo systemctl stop isotope-server` |

The key, the bans and the [log files](commands.md#logs-and-crash-reports) are in `/srv/isotope/.config/isotope`, for an exported server in its folder under `games` there. Only the key and the bans move if `key-folder` names another one. After the command `stop`, it stays off until someone starts it again, because that is no failure.

### Windows

The Task Scheduler, which every Windows has, can run the server without anybody signed in. Put `isotope-server.exe`, `server.toml` and the project in a folder such as `C:\isotope`. Set `key-folder = "keys"` in the settings, so that the key and the bans are there too. Then run this in PowerShell as an administrator:

```powershell
$run = 'do { .\isotope-server.exe --settings server.toml; if ($LASTEXITCODE) { Start-Sleep 5 } } while ($LASTEXITCODE)'
$action = New-ScheduledTaskAction -Execute "powershell.exe" -Argument "-NoProfile -Command $run" -WorkingDirectory "C:\isotope"
$trigger = New-ScheduledTaskTrigger -AtStartup
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit 0 -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName "Isotope server" -Action $action -Trigger $trigger -Settings $settings -User "NT AUTHORITY\LOCAL SERVICE"
icacls C:\isotope /inheritance:r /grant "*S-1-5-19:(OI)(CI)M" "*S-1-5-32-544:(OI)(CI)F" "*S-1-5-18:(OI)(CI)F"
netsh advfirewall firewall add rule name="Isotope server" dir=in action=allow protocol=UDP localport=27500
Start-ScheduledTask -TaskName "Isotope server"
```

- **`$run`** starts the server again 5 seconds after a crash. The Task Scheduler's own setting for that doesn't help, because it counts a program that has started as a success, however it ends.
- **`LOCAL SERVICE`** is an account of Windows with few rights. It can write only to folders that you let it.
- **`icacls`** lets this account (`S-1-5-19`) change the folder, and otherwise only administrators and Windows itself. Without it, everyone with an account on the computer could read the passwords.
- **`localport`** has to be the port in `listen`, if you chose another one.

Stop the server with the command `stop`, in the folder `C:\isotope` and as an administrator. Then the players are told, and it stays off until `Start-ScheduledTask` or the next start of the computer. Don't use `Stop-ScheduledTask`, which can end PowerShell and leave the server running:

    .\isotope-server.exe --administer 127.0.0.1#FINGERPRINT --password-file password.txt stop

The [log files](commands.md#logs-and-crash-reports) of this account are in `C:\Windows\ServiceProfiles\LocalService\AppData\Roaming\Isotope\logs`. To have them elsewhere, set the variable `ISOTOPE_LOG_FOLDER` for the whole computer.
