# Recorded games

A game can write down everything that comes into it, such as the keys of its players, and run again from that file just as it was. So a bug that someone has met once can be looked at as often as needed, from every side, or checked in an automatic test.

## Record

    isotope-game --project my-game --record recordings
    isotope-server --project my-game --record recordings

The folder gets a new file for each map that is played, with the name of the map and the time in UTC, such as `start-2027-01-31-183000.recording`. Programs that were [exported](export.md) can do this too, so a player can send you one. A server can also have the folder in its [settings](servers.md#settings).

A recording begins when the map does, and ends with it. It ends early, which the log says, if scripts change meanwhile. If the program crashes, all but the last second is there.

Two players need about 1 kB per second. A file can have 512 MB, which are many hours.

### What is in it

What the players press and where they look, when they join and leave, how long their packets need, and which [cheats](multiplayer-security.md#cheats) they use. It also has the [rules](servers.md#rules), a [saved game](saves.md) that was loaded, and the values that scripts keep from one map to the next.

It has no addresses. Without another option, it also has no names and not what players write, only that someone wrote something. With `--record-texts`, the programs record names and texts too. Tell the players of a server before, because only they can agree to it.

If a script keeps the name of a player or stores it in a saved game, a recording that goes on from there has it too.

## Watch

    isotope-game --project my-game --replay recordings/start-2027-01-31-183000.recording

You fly through the game and change nothing in it. The keys are those of the [controls](controls.md):

| Key | What it does |
|---|---|
| `P` | Pauses, and goes on. You can fly during a pause. |
| Left and right arrow | Slower, down to an eighth of the speed, and faster, up to four times |
| The keys to walk | Fly where you look. The one for walking slowly makes you slower. |
| Jump and duck | Fly up and down |
| The key for cameras, `V` | Shows what the first player sees, then the next one, and then flies again from there |

The bottom of the picture says how far the game is, and from when on it is not as in the recording.

## Play it without a window

    isotope-editor replay-game --folder my-game --file recordings/start-2027-01-31-183000.recording

This takes about a second for several minutes. `difference` has the first moment that is not as in the recording, and `farthest` says how far a player was at most from where they were then. For an automatic test, add `--must-match`: the command then fails if anything is different.

`difference` says `players` if it is about where players are or look, chance, or how many entities there are. That is compared for every tick, 60 times a second. `world` means anything else, such as a value of an entity, which is compared once a second. So that change came within the second before.

After a repair, the game goes another way on purpose. Then look at `farthest` or watch the game, instead of asking for an exact match.

## What has to be the same

- **The engine.** A recording only works with versions whose players move in the same way and whose packets are the same. Others refuse it.
- **The map.** Without exactly the same one, the recording is refused.
- **The scripts.** With others, the game starts anyway, and `doubts` and the log say so. The new scripts may do the same, and this shows whether they do.
- **Names and texts.** Without `--record-texts`, players have other names when the game runs again, such as `Player 1`, and scripts can't [read what they wrote](scripts.md#players-who-write-to-each-other). A script that keeps or shows either makes a difference. `names_left_out` and `texts_left_out` say how many there were. Record with texts if you want to compare such a game exactly.
- **The model of the players.** It decides what shots hit. Nothing warns about another one.

Scripts go the same way again, also with `random` and `math.random`, and so do players who fall. This is what can differ:

- `math.random` outside of functions, while a script is loaded, unless the script calls `math.randomseed` before
- what `tostring` makes of a table or a function
- the order of `pairs` in a table whose keys are tables or functions
- a script that was [stopped because it took too long](scripts.md#limits), or entities that had to wait for the next step because all scripts together took too long, as both depend on how busy the computer is

### Other systems

Windows, macOS and Linux calculate sines and the like a little differently, so a game that was recorded on one of them is not exactly the same on another. `doubts` says so. Measured on 2027-01-01 with three games of 2 minutes in `examples/test-level`, recorded on Linux with a player who ran about, jumped and used things by chance:

| Played again on | First difference after | Farthest from the recording |
|---|---|---|
| Linux, another computer | none | 0 |
| Windows, x86-64 | 10, 11 and 37 seconds | 0.0007 mm |
| macOS, Apple silicon | 10, 11 and 37 seconds | 0.002 mm |

So on another system, look at `farthest` instead of `difference`. This is no promise: a tiny difference can decide whether someone just reaches a ledge, and then grows. For exact tests, use recordings from the same system.

The map has to be the same byte by byte there too. Git on Windows can change the ends of lines, and then the recording is refused. `*.map -text` in the file `.gitattributes` of your project prevents that.
