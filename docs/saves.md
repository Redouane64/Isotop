# Saved games

A saved game is one file, `NAME.save`. The game chooses the name: up to 32 small letters, digits, `-` and `_`. No name means anything to the engine, so `quick` and `auto` are only special if the game treats them so. People can rename a file, copy it to another computer or delete it.

> The engine can write and read these files, and scripts can ask for it, but no program does what they ask yet.

## In scripts

A [script](scripts.md) decides when to save and what that means. Nothing saves by itself.

| Function | What it does |
|---|---|
| [`save_game("quick")`](script-functions.md#save_game) | Saves everything after this step |
| [`load_game("quick")`](script-functions.md#load_game) | Goes on from there. Without a name, from the newest saved game |
| [`change_map("maps/cellar.map", "stairs")`](script-functions.md#change_map) | Ends this map and starts another |
| [`keep("coins", 3)`](script-functions.md#keep), [`kept("coins")`](script-functions.md#kept) | Remembers a value for the whole game |

All but the last two are for someone who plays alone. On a server for several players they do nothing, and the log says so once. `keep` works there too, until the server ends.

This saves when the player gets somewhere, and goes back to it when they fall into a pit:

```luau
entity_type("checkpoint", "Saves the game once")
state("reached", false, "Whether the player was here")

function touched(self, player)
	if not get(self, "reached") then
		set(self, "reached", true)
		save_game("checkpoint")
	end
end
```

```luau
entity_type("pit", "Whoever falls onto it goes back to the last saved game")

function touched(self, player)
	load_game()
end
```

### What comes back

The world goes on in the middle of a movement: doors, lifts, thrown things, timers, properties and the music. So does the player: place, speed, view, what they hold, carry and pull, and the texts on their screen. The world waits until they are there.

- **Variables of a script are not saved**, only properties and what `keep` keeps. Use `state` for whatever an entity must remember. Its function `started` is not called again.
- **The weapon of a player is not saved yet**, nor its ammunition. After loading, the hands are empty, so the script that gave them the weapon with `player_arm` has to do it again.
- Sounds, flashes and messages that have begun are not repeated.

### Another map

A map is always new when the player gets there, also the second time. The player takes along what they hold, but not a weapon, and everything kept with `keep`. To remember something about a map, such as an opened gate, keep it under a name of your own, and look at it in `started`.

The place is the name of an entity on the new map. With shapes, such as a mat or a lift, the player appears on top of them. An entity without shapes needs a property `place`:

```luau
entity_type("arrival", "Where players come in from another map")
property("place", vector.zero, "Where their feet are")
```

```text
entity arrival name stairs place "3 -2 0"
```

There the player goes on looking and moving the same way, so that a corridor can go on from one map to the next. If there is no such place or no room, the log says so, and they start at a spawn, standing still and looking the way that the map says.

## Where they are

In the folder of the game, inside the one for [player and machine settings](projects.md#player-and-machine-settings). On Linux, for example:

    ~/.config/isotope/games/crossing-0123456789abcdef/saves/quick.save

The folder of a game has a part of its name, and a number calculated from the whole name, so that two games never share one. **A project that gets another `name` therefore starts with an empty folder.** Change `version` instead.

## What is in one

- The name and version of the project, and the version of Isotope
- The map, with a checksum of its file
- When it was saved, and how long it was played
- A picture of up to 320 x 180 pixels, if the game wants one
- Up to 256 values of the game's own: numbers, vectors, `true` or `false`, and texts of up to 256 bytes. They have names like those of saved games.
- The state of the game

A list of saved games shows all but the state, without reading the rest of the file. A file has at most 64 MB, and a game at most 200 files.

## After an update

| What changed | What happens |
|---|---|
| The version of the project, or the map | The program that loads it is told, and decides. Small changes often do no harm. |
| Isotope is newer | It loads, as long as Isotope still knows the old format. Otherwise the error says so. |
| Isotope is older than the one that saved | It is refused if the format changed. |

If the map changed, what is in the save wins: a door that was added later is missing, and everything else that moves is where it was. If a wall is now where the player was, they start at a spawn. A save with a door or a type of entity that the map or the project no longer has can't be loaded.

A save of another project is always refused.

## When something goes wrong

A program that stops while it saves leaves the old file as it was. Two programs can save at the same time: each file then comes from one of them, never from both.

Checksums find damage. A damaged file, or one from a newer Isotope, stays in the list with the reason. Damage in the state is only found when the game is loaded.

They don't show who made a file. A saved game from a stranger is checked like any other file, but it can hold any state that the game allows.

## For programs

The crate `saves` does all this. `Folder::for_project` finds the folder, and has `list`, `newest`, `read`, `write` and `delete`. `crates/saves/src/file.rs` describes the format.

`game_server::Server` makes the state with `save`, and `restore` gives it to a new server of the same map, before anyone joins. What scripts keep is not in the state: write `World::kept` into `Info::values`, and give it back with `Server::keep`. `traveler` and `receive_traveler` do the same for a change of maps. `take_asks` tells what scripts ask for after each `update`.
