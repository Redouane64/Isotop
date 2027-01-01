# Make your first game

This guide goes from nothing to a small game that you can give to others. It is called "The vault": the player collects three relics in a room, which opens a door, and wins on the other side. You write a map, two scripts, a display and two menus. All of them are text, and all are on this page.

You need no other page on the way, and you don't need to know how to program. A coding agent can follow this guide too.

## 1. Get the programs

There are three: `isotope-editor` makes games, `isotope-game` plays them, and `isotope-server` lets others join.

- **Ready-made:** [the README](../README.md#ready-made-programs) says where they are. Unpack all three into one new folder.
- **From the source:** [install what building needs](../README.md#build-it), run `cargo build --release` in the repository, and find them in `target/release`.

Open a terminal in the folder with the programs (on Windows, PowerShell), and stay there for the whole guide. This shows that it works:

```sh
./isotope-editor --help
```

## 2. Create a project

A project is the folder that holds a game. This makes one with the name `vault`:

```sh
./isotope-editor create-project --folder vault --author "Your name" --name "The vault"
```

It has a map to walk around in already. Open it in the editor to look at it, or go on. If no window opens on Linux, the error says what to install.

```sh
./isotope-editor --edit vault
```

## 3. Build the map

A map is a text file with one statement on each line. Replace everything in `vault/maps/start.map` with this:

```text
isotope-map 1

ambient 30 32 38
light at 0 0 3.5  color 255 225 180  brightness 4  radius 12
light at 10 0 3.5  color 150 190 255  brightness 4  radius 10

spawn at -5 0 0  facing 0

# Floor, ceiling and the walls around both rooms.
box min -6.5 -4.5 -0.5  max 14.5 4.5 0    texture tiles
box min -6.5 -4.5 4     max 14.5 4.5 4.5  texture concrete
box min -6.5 -4.5 0     max -6 4.5 4      texture bricks
box min 14 -4.5 0       max 14.5 4.5 4    texture bricks
box min -6 -4.5 0       max 14 -4 4       texture bricks
box min -6 4 0          max 14 4.5 4      texture bricks

# The wall between them, with an opening for the door.
box min 6 -4 0      max 6.5 -1 4   texture concrete
box min 6 1 0       max 6.5 4 4    texture concrete
box min 6 -1 2.5    max 6.5 1 4    texture concrete

# The door stays shut until something activates it. Then it rises and stays open.
entity door  name gate  move "0 0 2.45"  wait -1
box min 6.1 -1 0  max 6.4 1 2.5  texture metal fit  entity gate

# The relics.
entity relic  name relic-1
box min -2.2 -0.2 0.8  max -1.8 0.2 1.2  texture lamp fit  entity relic-1
entity relic  name relic-2
box min 3.7 2.8 0.8  max 4.1 3.2 1.2  texture lamp fit  entity relic-2
entity relic  name relic-3
box min 3.7 -3.2 0.8  max 4.1 -2.8 1.2  texture lamp fit  entity relic-3

# The vault counts them. Whoever reaches the crate in the second room has won.
entity vault  name vault  door gate
entity trigger  name finish  target vault  min "11 -4 0"  max "14 4 3"  wait -1
box min 12 -1 0  max 13 1 1  texture crate
```

- All numbers are metres, and the third one is the height. `min` and `max` are opposite corners of a box. Everything is made of boxes here, also the room itself.
- An `entity` is something that does something. A box with `entity gate` at its end belongs to the entity with the name `gate`.
- `door` and `trigger` are [types of entities that the engine brings](entity-types.md). `relic` and `vault` are not: your scripts will make them.

Check the map:

```sh
./isotope-editor compile-map --folder vault
```

It warns that `relic` and `vault` are unknown, and that the trigger finds no `vault`. Both are right so far. If it shows an error with a line instead, compare that line with the one above. Now take a picture, and open `vault/room.png`:

```sh
./isotope-editor screenshot --folder vault --output vault/room.png
```

You see a brick room with three white boxes, the relics, and a metal door at its end. A warning about the renderer `gl` doesn't matter, because `soft` can make pictures too. Commands never replace a picture, so delete an old one first.

## 4. Write the scripts

A script says what one type of entity does. It is written in [Luau](https://luau.org). Save this as `vault/scripts/relic.luau`:

```luau
entity_type("relic", "Something to collect by touching it")
needs_shapes()

function touched(self, player)
	tell("collected")
	remove(self)
end
```

The engine calls `touched` when a player comes to the box. The relic tells all other scripts that it was `collected`, a word that this game made up, and disappears.

Somebody has to listen. Save this as `vault/scripts/vault.luau`:

```luau
entity_type("vault", "Counts relics, opens a door once all are found, and ends the game")
links("door", "What opens then")
property("needed", 3, "How many relics there are")
state("found", 0, "How many were collected")
state("began", -1, "When the first player appeared, or -1")
state("seconds", -1, "How long the game took, or -1 before the end")
share("seconds")

local function show_count(self)
	show_text("top left", `Relics: {get(self, "found")} / {get(self, "needed")}`)
end

function tick(self)
	if get(self, "began") < 0 and #players() > 0 then
		set(self, "began", time())
		show_count(self)
		show_message("Find three relics to open the vault", 5)
	end
end

function told(self, message)
	if message ~= "collected" then
		return
	end
	set(self, "found", get(self, "found") + 1)
	show_count(self)
	if get(self, "found") == get(self, "needed") then
		activate_links(self, "door")
		show_message("The vault is open", 4)
	end
end

function activated(self)
	if get(self, "seconds") < 0 then
		set(self, "seconds", time() - get(self, "began"))
	end
end
```

- `links` lets the map say what to open: the line with `entity vault` has `door gate`.
- `property` is a value that a map can change, and `state` one that the vault has to remember.
- The engine calls `tick` 60 times a second, `told` when a script tells something, and `activated` when the trigger in the second room sees a player.
- `share` lets the next script read the value.

Check both. There are no warnings left:

```sh
./isotope-editor compile-map --folder vault
```

## 5. Show that the player has won

Scripts like these run once for all players, on the server. A view script draws on the screen of each player. Save this as `vault/view-scripts/won.luau`:

```luau
function draw()
	local seconds = shared_value("vault", "seconds")
	if seconds and seconds >= 0 then
		draw_box("middle", 300, 90, 0, 0, vector.zero, 0.7)
		draw_text("middle", "You won!", 0, -16, 32, vector.create(255, 220, 0))
		draw_text("middle", string.format("Your time: %.1f seconds", seconds), 0, 20, 16)
	end
end
```

## 6. Add menus

The engine has no menus of its own. Save this as `vault/menus/main.toml`:

```toml
[background]
color = "#141a24"

[style]
align = "center"
fill = "#1c2430"
focused = { fill = "#d9a441", color = "#101010" }

[[panels]]
at = "center"
width = 240

[[panels.parts]]
kind = "text"
text = "The vault"
style = { size = 40, color = "#d9a441" }

[[panels.parts]]
kind = "button"
text = "Play"
does = "play"

[[panels.parts]]
kind = "button"
text = "Quit"
does = "quit"
```

Save this, which opens when the player presses Escape, as `vault/menus/pause.toml`:

```toml
like = "main"
pauses = true

[background]
color = "#00000099"

[[panels]]
at = "center"
width = 240

[[panels.parts]]
kind = "button"
text = "Go on"
does = "close"

[[panels.parts]]
kind = "button"
text = "Start again"
does = "play"

[[panels.parts]]
kind = "button"
text = "Leave"
does = ["leave", "open main"]
asks = "Leave the game?"
yes = "Leave"
no = "Stay"
```

The game has to know which menu is for what. Replace everything in `vault/isotope.toml` with this, and write your own name into it:

```toml
format = 1
name = "The vault"
version = "0.1.0"
author = "Your name"
license = "All rights reserved"
engine = "0.1.0"
start_map = "maps/start.map"
start_menu = "main"

[play]
pause_menu = "pause"
```

See whether everything fits together, and what the menu looks like:

```sh
./isotope-editor check-project --folder vault
./isotope-editor screenshot-menu --folder vault --menu main --output vault/menu.png
```

`try-menu` presses the buttons, still without a window. Save these as `buttons.json`, beside the folder `vault`:

```json
{
  "folder": "vault",
  "press": ["Play", "Escape", "Leave", "Leave"]
}
```

On Linux and macOS:

```sh
./isotope-editor try-menu --input - < buttons.json
```

In PowerShell on Windows:

```powershell
Get-Content buttons.json | ./isotope-editor try-menu --input -
```

`starts` has to say `maps/start.map` after **Play**. Escape opens the pause menu, the first **Leave** asks the question, and the second one answers it, so `main` is open again.

## 7. Play it

```sh
./isotope-game --project vault
```

Press **Play** and click to look around. W A S D move, Space jumps, and Escape opens your pause menu. Walk through the three white boxes, and then through the door.

You can change a script, save it, and the running game uses it at once. Maps and menus are read when you play again.

## 8. Let the computer play it

Testing by hand takes long once a game grows, and a coding agent can't do it at all. `run-game` plays without a window, in less than a second. Save these moves as `play.json`, beside the folder `vault`:

```json
{
  "folder": "vault",
  "moves": [
    { "seconds": 1, "forward": 1 },
    { "seconds": 0.5 },
    { "seconds": 0.5, "side": -1 },
    { "seconds": 0.5 },
    { "seconds": 1, "side": 1 },
    { "seconds": 2 },
    { "seconds": 0.3, "side": -1 },
    { "seconds": 0.5 },
    { "seconds": 1.5, "forward": 1 },
    { "seconds": 0.5 }
  ]
}
```

On Linux and macOS:

```sh
./isotope-editor run-game --input - < play.json
```

In PowerShell on Windows:

```powershell
Get-Content play.json | ./isotope-editor run-game --input -
```

It walks through the first relic, to the left one, to the right one, and through the door. At the end, `events` says that `gate` was `activated`, `moved` and `rested`, and that `vault` was `activated`, which is the win. `warnings` is `none`, so no script made a mistake on the way. If you change the map, change the moves too. [Players run 8 metres in a second](maps.md#sizes-that-matter-to-players), and slide about 1.6 metres when they stop. So change one move, look at the `position` after it, and go on from there.

`run-game` doesn't show what is on the screen. `screenshot` does, and both can start anywhere. Save this as `picture.json`:

```json
{
  "folder": "vault",
  "output": "vault/won.png",
  "start": { "position": [9, 0, 1.7] },
  "moves": [{ "seconds": 1, "forward": 1 }]
}
```

Then `vault/won.png` shows "You won!" (in PowerShell, begin with `Get-Content picture.json |` again):

```sh
./isotope-editor screenshot --input - < picture.json
```

## 9. Give it to others

```sh
./isotope-editor export-game --folder vault --output vault-game
```

The new folder `vault-game` has the game as one program with its name, `The vault`, and `LICENSES.txt`. Give away both, for example in a ZIP file. `--system windows`, `linux` or `macos` exports for another system, if you [have its programs](export.md#export-a-game).

With `--server`, you get the server of your game. Others join it with the game and `--connect`, followed by the address of your computer:

```sh
./isotope-editor export-game --folder vault --output vault-server --server
```

All players collect relics together then, and all see who has won.

## When something doesn't work

| Ask | It finds |
|---|---|
| `check-project` | Mistakes in `isotope.toml`, menus and keys |
| `compile-map` | Mistakes in the map, and scripts that can't be loaded |
| `run-game` | Mistakes that scripts make while they run, and what entities do |
| `screenshot` | What people see, with texts on the screen and view scripts |
| The [log](commands.md#logs-and-crash-reports) | Everything else, also what scripts write with `log` |

- **An entity does nothing:** its name must be the same in the line with `entity` and in those of its boxes.
- **Nothing is on the screen:** the name in `shared_value` must be that of the entity, and the script must `share` the value.
- **The moves miss something:** the `position` after each move says where the player was.

## Where to go next

| To | Read |
|---|---|
| Build maps with the mouse | [The window of the editor](editor.md#build-with-the-mouse) |
| Add lifts, trains, water, ladders and lamps | [Map files](maps.md), [entity types](entity-types.md) and [map statements](map-statements.md) |
| Write other scripts | [Scripts](scripts.md) and [all their functions](script-functions.md) |
| Let players hold and use things | [Item scripts](item-scripts.md) |
| Use your own pictures, sounds and models | [Assets](assets.md), [materials](materials.md) and [models](models.md) |
| Add keys, settings, saved games and translations | [Controls](controls.md), [settings](settings.md), [saved games](saves.md) and [translations](translations.md) |
| Let a coding agent help | [Connect a coding agent](agents.md) |
| See everything that the editor can do | [Command line](commands.md) and [all commands](command-reference.md) |
