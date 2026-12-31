# Saved games

A saved game is one file, `NAME.save`. The game chooses the name: up to 32 small letters, digits, `-` and `_`. No name means anything to the engine, so `quick` and `auto` are only special if the game treats them so. People can rename a file, copy it to another computer or delete it.

> The engine can write and read these files, but no program uses them yet.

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

A save of another project is always refused.

## When something goes wrong

A program that stops while it saves leaves the old file as it was. Two programs can save at the same time: each file then comes from one of them, never from both.

Checksums find damage. A damaged file, or one from a newer Isotope, stays in the list with the reason. Damage in the state is only found when the game is loaded.

They don't show who made a file. A saved game from a stranger is checked like any other file, but it can hold any state that the game allows.

## For programs

The crate `saves` does all this. `Folder::for_project` finds the folder, and has `list`, `newest`, `read`, `write` and `delete`. `crates/saves/src/file.rs` describes the format.
