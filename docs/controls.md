# Controls

A game names its own actions and chooses their usual keys, in a text file in the folder `controls` of a [project](projects.md). Players can then have other keys. [The settings of the project](projects.md#choices-for-all-maps-or-one) say which file holds, also for single maps:

    [play]
    controls = "usual"             # controls/usual.toml

Each table of the file is an action:

    [jump]
    label = "Jump"
    keys = ["Space", "controller south"]
    does = "jump"

    [flare]
    label = "Throw a flare"
    keys = ["G", "mouse right"]

    [quick-save]
    keys = ["F5"]
    request = "save quick"

The file is the whole truth: what it leaves out has no key. Without a file, or if it has a mistake, [the keys of the engine](#the-keys-of-the-engine) hold. The log and `check-project` show mistakes.

An action has a name of up to 32 small letters, digits, `-` and `_`. A file can have 64 actions, and no key belongs to two of them.

| Setting | Value | Without it |
|---|---|---|
| `label` | What players read, up to 100 characters | The name |
| `keys` | A list of up to 8 [keys](#keys). Players are told the first one. | It has no key, but a [menu](menus.md#what-buttons-do) can press it |
| `does` | [Something that the engine does](#what-the-engine-does) | |
| `request` | What the game asks the program for, as [buttons of menus](menus.md#what-buttons-do) do, except `press` | |
| `changeable` | `false` keeps players from changing its keys | `true` |

An action has `does` or `request`, or neither. One with neither is the game's own, and a game can have 16 of these. [Scripts](#in-scripts) decide what they do.

> **Not connected yet:** the game reads these files, but nothing carries out requests so far, and no menu shows or changes keys. No program gets presses from a controller yet either.

## In scripts

A script on the server asks what each player does with an action of the game's own:

    function tick(self)
        for _, player in players() do
            if was_pressed(player, "flare") then
                log("a flare")
            end
        end
    end

[`is_held`](script-functions.md#is_held) tells whether a player holds its key, and [`was_pressed`](script-functions.md#was_pressed) whether they pressed it since the last step. A press counts however short it was. A name that the game doesn't have is a mistake, and the log says which there are. In `examples/test-level`, `scripts/hands.luau` empties the hands of a player who presses Q.

[View scripts](view-scripts.md#keys-settings-and-menus) can ask the same about their own player, and which key an action has.

The files of the server count. If a player's own project has other actions, those with the same names still work, and nothing else happens.

## What the engine does

| `does` | |
|---|---|
| `forward`, `back`, `left`, `right` | Moves the player |
| `walk` | Makes moving slower while it is held |
| `jump`, `duck` | |
| `use` | [Uses what the player looks at](maps.md#the-use-key) |
| `next-camera` | Changes to the next of [the cameras](projects.md#project-settings) |
| `fire`, `reload` | For [weapons](weapons.md) |

## Keys

Keys of the keyboard go by their place, named after the US layout. So `W`, `A`, `S` and `D` are in the same place on every keyboard.

| | Names |
|---|---|
| Letters, digits | `A` to `Z`, `0` to `9` |
| Signs | `-` `=` `[` `]` `\` `;` `'` `,` `.` `/` |
| Named | `Up`, `Down`, `Left`, `Right`, `Space`, `Shift`, `Control`, `Alt`, `Tab`, `Enter`, `Backspace`, `Insert`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, and `Backquote`, left of `1` |
| Function | `F1` to `F12`, except `F3` and `F11` |
| Numeric pad | `numpad 0` to `numpad 9`, `numpad +`, `numpad -`, `numpad *`, `numpad /`, `numpad .`, `numpad enter` |
| Mouse | `mouse left`, `mouse right`, `mouse middle`, `mouse back`, `mouse forward`, `wheel up`, `wheel down` |
| Controller | `controller up`, `down`, `left`, `right`, `south`, `east` |

In TOML, write the backslash in single quotes: `'\'`.

No action can have Escape, because it must always free the mouse. F3 shows the [debug view](interface.md), and F11 switches full screen on some systems.

While the mouse is free, the first click only catches it again. Each step of the wheel presses its key once.

## What players change

Giving a key to an action takes it from the one that had it. It replaces the other keys of the action on the keyboard and mouse, but not those on the controller, and the other way round.

Changes are kept in `controls.toml`, in [the folder of the game](saves.md#where-they-are), and never in the project:

    [usual]
    jump = ["J", "controller south"]

There is a table for each file of controls, and `[Isotope]` for the keys of the engine. It only has what is different, so an update of the game still changes the rest. What no longer fits the game is ignored, and the log says so.

## The keys of the engine

    [forward]
    label = "Forward"
    keys = ["W"]
    does = "forward"

    [back]
    label = "Back"
    keys = ["S"]
    does = "back"

    [left]
    label = "Left"
    keys = ["A"]
    does = "left"

    [right]
    label = "Right"
    keys = ["D"]
    does = "right"

    [walk]
    label = "Walk slowly"
    keys = ["Shift"]
    does = "walk"

    [jump]
    label = "Jump"
    keys = ["Space"]
    does = "jump"

    [duck]
    label = "Duck"
    keys = ["Control"]
    does = "duck"

    [use]
    label = "Use"
    keys = ["E"]
    does = "use"

    [fire]
    label = "Fire"
    keys = ["mouse left"]
    does = "fire"

    [reload]
    label = "Reload"
    keys = ["R"]
    does = "reload"

    [next-camera]
    label = "Change the camera"
    keys = ["V"]
    does = "next-camera"

## For programs

The crate `controls` reads the files: `load` finds those of a map, and `PlayerControls` adds and keeps what the player changed. It knows keys only by name, so a server can use it too. In `game_client`, `Client` turns presses into actions. It has `controls`, `change_key`, `reset_controls`, `press`, `take_requests` and `own_actions`, and `pressed_key` tells a menu which key the player presses. The server gets the names with `Server::set_actions` and tells them to everyone who joins, so both agree on which bit of a command is which action.
