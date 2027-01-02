# Menus

A menu is a text file in the folder `menus` of a [project](projects.md). The engine has none of its own: the game chooses which there are, what is in them, how they look and what they do. [The settings of the project](projects.md#choices-for-all-maps-or-one) name those that open by themselves, such as when the game starts.

They open by themselves in three places:

- **Without a game:** the `start_menu`. It is always there, so neither Escape nor `close` leads out of it.
- **While a map loads:** the `loading_menu`, until the map is there. This one stays as well. It is already open while the game connects to a server.
- **While playing:** the `pause_menu`, when someone presses Escape.

While a menu is open, the mouse is free, and nothing that someone presses reaches the game. After the last one, the game takes the mouse again. Everything else behind the menu goes on, unless the menu [`pauses`](#the-screen).

Isotope reads the files again whenever the first menu opens, so you can change one while the game runs. One with a mistake is left out. The log says why, and `check-project` finds such mistakes, as well as names of missing files, settings and actions.

`screenshot-menu` [takes a picture](commands.md#pictures-of-a-menu) of a menu without starting the game, and `try-menu` [presses its buttons](commands.md#press-buttons-in-menus) and says what each one does. In the window of the editor, the panel [**Files**](editor.md#change-menus-controls-and-other-files) changes menus and shows them.

[A whole set](#start-from-the-example) is ready to use and to change. This is a single menu, `menus/pause.toml`:

    pauses = true

    [background]
    color = "#00000099"            # black, and the game shines through

    [sounds]
    move = "tick"                  # sounds/tick.wav
    choose = "click"

    [style]
    align = "center"
    fill = "#1c2430"
    focused = { fill = "#d9a441", color = "#101010" }

    [[panels]]
    at = "left"
    width = 220

    [[panels.parts]]
    kind = "text"
    text = "Pause"
    style = { size = 32, color = "#d9a441" }

    [[panels.parts]]
    kind = "button"
    text = "Go on"
    does = "close"

    [[panels.parts]]
    kind = "button"
    text = "Load"
    does = "open load"             # menus/load.toml
    enabled_when = "has save"

    [[panels.parts]]
    kind = "setting"
    text = "Volume"
    setting = "volume"

    [[panels.parts]]
    kind = "button"
    text = "Leave"
    does = ["leave", "open main"]
    asks = "Leave without saving?"
    yes = "Leave"
    no = "Stay"

Every menu works with the mouse, the keyboard or a controller alone, as [the interface](interface.md#buttons-and-text-fields) does. Only typing into a text needs a keyboard.

Sizes are in units. A screen has at least 480 x 270 of them, however small the window is. [Sizes](interface.md#sizes) explains more. Colors are `"#rrggbb"`, or `"#rrggbbaa"` where the last two digits say how solid they are: `00` can't be seen, `ff` hides everything behind it.

A mistake, such as a setting that this page doesn't name, is reported with its line and what belongs there.

## Start from the example

`examples/menus` is a small project with everything that a game usually needs: a start menu, a list of servers to play with others, a [chat](#what-others-wrote), a pause, settings with pages for sound, picture and controls, places to save in, loading, deleting and credits, and questions before anything is lost. Try it with `isotope-game --project examples/menus`. If you only have the programs, [download the repository](https://github.com/Redouane64/Isotop/archive/refs/heads/main.zip) for its examples.

**To have your own copy,** which is best if you want to change much, copy these into your project: the folders `menus` and `controls`, `settings.toml`, and `view-scripts/clock.luau`, which one of the settings is for. The chat also needs `scripts/chat.luau`, and the line `entity chat  name chat` in each of your maps.

**To use it as a package,** which leaves its files in one piece:

```sh
isotope-editor build-package --folder menus --output menus.package
isotope-editor install-package --folder my-game --package menus.package
```

A package can't have a `settings.toml`, so copy that into your project, or add its table `[clock]` to yours. Without it, "Show a clock" can't be chosen, and the log has a mistake from the clock. `check-project` doesn't warn about that, because it leaves out what is inside packages.

**In both cases,** say in your `isotope.toml` that your game uses them:

```toml
start_menu = "main"            # above the first [table]

[play]
pause_menu = "pause"
loading_menu = "loading"
controls = "usual"
```

Then make them your own:

- `menus/main.toml` has the name of the game, and the look of all of them, because the others are [`like`](#the-screen) it.
- To change a menu of the package, make your own file with the same name, such as `menus/credits.toml`. It takes the place of the other.
- The key T opens the chat, `menus/chat.toml`. Each map needs the line `entity chat  name chat`, or nobody gets what others write.
- To leave out a menu, delete the button that opens it, and the file.

`examples/test-level` shows another way: a pause menu of large words, which saves and loads without other menus, and no start menu.

## The screen

| Setting | Value | Without it |
|---|---|---|
| `like` | The name of another menu, which gives this one its `background`, `sounds`, `style` and `question`. What the menu has itself takes the place of the whole table. The other one can be `like` a third, and so on, up to 8. | |
| `pauses` | Whether the game and its sounds stand still while the menu is open, also behind other menus opened from it. Only possible for someone who plays alone. | `false` |
| `escape_closes` | Whether Escape, or the right button of a controller, goes back to the menu before | `true` |
| `music` | A file in the folder `music`, without the ending. It also plays in menus opened from this one, unless they have their own. The music of the game waits meanwhile. | |
| `background.color` | Lies over the game | |
| `background.picture` | A file in the folder `textures`, without the ending. It covers the whole screen, and parts of it are cut off if the screen has another shape. | |
| `sounds.move` | A file in the folder `sounds`, without the ending: heard when the focus moves | |
| `sounds.choose` | Heard when someone chooses or changes something | |
| `style` | [The look](#style) of all parts | |
| `question` | The look of questions, with the settings of a panel except `columns`, `when` and `parts` | A dark box in the middle |
| `panels` | At least one, up to 16 | |

## Panels

Each `[[panels]]` holds parts below each other. If they are taller than the panel or the screen, people can scroll.

| Setting | Value | Without it |
|---|---|---|
| `at` | `"top left"`, `"top"`, `"top right"`, `"left"`, `"center"`, `"right"`, `"bottom left"`, `"bottom"` or `"bottom right"` | `"center"` |
| `margin` | Two numbers: how far it is from the side, and from the top or bottom. In the middle, they move it right and down instead. | 16 from each side |
| `width` | From 40 to 4000, but never wider than the screen | 240 |
| `height` | From 20 to 4000 | As its parts need |
| `columns` | How many parts are side by side, from 1 to 8. They fill one row after the other. | 1 |
| `column_widths` | A number from 1 to 100 for each column: its share of the width. With `[3, 1]`, the first of two columns gets three quarters. | All are equally wide |
| `gap` | Between parts, from 0 to 200 | 8 |
| `padding` | Between the edge and the parts, from 0 to 200 | 12 |
| `fill`, `border` | Colors | |
| `corner` | How round the corners are: the radius, from 0 to 200 | 0 |
| `when` | [Shows it only then](#only-sometimes) | |

## Parts

Each `[[panels.parts]]` has a `kind`. A panel has up to 128.

| Kind | Shows | Settings |
|---|---|---|
| `"text"` | A text. `\n` starts a new line. | `text` |
| `"picture"` | A file in the folder `textures`, or one of the engine's own textures | `picture`, and `height` if it should not be as wide as the panel |
| `"space"` | Nothing | `height` |
| `"button"` | A button | `text`, [`does`](#what-buttons-do), and maybe a question |
| `"setting"` | A [setting](settings.md) and its value | `text`, `setting` |
| `"key"` | An action and its [keys](controls.md). Choosing it lets people press another key, mouse button or button of a controller. Escape keeps the old one. | `action`; `text` instead of the name of the action; `waiting`, shown until a key is pressed, otherwise `...` |
| `"saves"` | The saved games | [`does`](#saved-games), and maybe a question; `empty`, a text for when there are none |
| `"progress"` | How much of a map is loaded | `height`, otherwise 8 |
| `"say"` | A field to [write to other players](#write-to-other-players) | Maybe `channel`, `text` and `does` |
| `"messages"` | [What others wrote](#what-others-wrote) | Maybe `height`, `gap`, `channels`, `names`, `name_colors`, `names_above`, `own`, `game`, `time`, `new` and `empty` |
| `"players"` | [Everyone in the game](#the-list-of-players) | `columns`; maybe `titles`, `sort`, `does` and `empty` |
| `"servers"` | [Servers to join](#find-servers) | `columns`, `does`; maybe `titles`, `shows`, `other_games` and `empty` |
| `"address"` | A field for the [address of a server](#find-servers) to join | Maybe `text` |

All have `style` and `when`, and those that people can choose have `enabled_when`.

How a setting looks depends on what it is. One that is on or off has a box. A number has a slider: the left and right keys change it by one step, so about 20 steps are best. For several choices, Enter or a click goes to the next, and the left and right keys go both ways. A text can be typed.

## What buttons do

`does` is one request or a list of up to 16, which are carried out in order:

| Request | Does |
|---|---|
| `open MENU` | Shows another menu of the game. If it is open already, goes back to it. |
| `back` | Goes back to the menu before |
| `close` | Closes all menus |
| `play`, `play maps/NAME.map` | Starts anew in the start map, or in this one |
| `join ADDRESS` | Joins a server. In a [list of servers](#find-servers), `join` without an address is for the chosen one. |
| `leave` | Ends the running game |
| `quit` | Ends the program |
| `save NAME` | Saves the game under this name, in place of an older one |
| `load`, `load NAME` | Goes on from the newest saved game, or from this one |
| `delete NAME` | Deletes a saved game |
| `press ACTION` | Presses the key of an action once |
| `reset controls`, `reset settings` | Gives all keys, or all settings that a menu of the game shows, the values that the game chose |
| `keep settings` | Keeps a setting that is [only being tried out](settings.md#settings-that-are-tried-out-first) |
| `show performance` | Opens the [performance view](performance-view.md), or closes it |
| `show network` | Opens the [network view](network-view.md), or closes it. Does nothing without a running game. |
| `show console` | Opens the [console](console.md), or closes it. Does nothing in a game without one. |
| `show shapes VIEW` | Shows a [debugging view](debug-shapes.md) such as `collision`, or hides it. Does nothing where cheats are not allowed. |

To make people confirm, add `asks` with the question, and `yes` and `no` with the two answers. `no` has the focus at first.

### Saved games

In the list of saved games, `load`, `save` and `delete` without a name are for the one that was chosen:

    [[panels.parts]]
    kind = "saves"
    does = "delete"
    asks = "Delete it?"
    yes = "Delete"
    no = "Keep"
    empty = "Nothing is saved yet."

A button for a new one needs a name. This one is only there until that name is taken, and the list with `does = "save"` can then replace it:

    [[panels.parts]]
    kind = "button"
    text = "Save in the first place"
    does = "save first"
    when = "no save first"

## Write to other players

A part of the kind `say` is a text field. Enter sends what is in it and empties it. This is a whole chat, `menus/chat.toml`:

    [[panels]]
    at = "bottom left"
    width = 400

    [[panels.parts]]
    kind = "say"
    channel = "team"
    text = "Write to your team"
    does = "close"

A key opens it, with an action in the [controls](controls.md):

```toml
[chat]
label = "Write to your team"
keys = ["T"]
request = "open chat"
```

| Setting | Value | Without it |
|---|---|---|
| `channel` | A word that only your game understands, such as `team`: up to 32 small letters, digits, `-` and `_` | Empty |
| `text` | What the field shows while it is empty | Nothing |
| `does` | [Requests](#what-buttons-do) that are carried out after Enter, also if the field was empty | The menu stays open |

The field has the focus as soon as the menu opens, so people can write at once. If there are several, the first one has it. What someone typed stays there while the menu is open, also behind other menus, and is gone when it closes. A text has up to 200 bytes: 200 English letters, or about 100 Greek or Arabic ones.

The engine only brings the text to the server. The scripts of the game decide who gets it, and without such a script nobody does: see [Players who write to each other](scripts.md#players-who-write-to-each-other). A part of the kind [`messages`](#what-others-wrote) shows what arrived.

## What others wrote

A part of the kind `messages` has the last 200 texts that arrived, the newest at the bottom. With a field below it, it is a whole chat:

    [[panels]]
    at = "bottom left"
    width = 420
    corner = 14
    fill = "#0c1118c8"

    [[panels.parts]]
    kind = "messages"
    height = 260
    channels = [
      { channel = "" },
      { channel = "team", label = "Team", color = "#6fb6ff" },
    ]
    names = { color = "#e6b873" }
    own = { color = "#ffffff", fill = "#ffffff14" }
    game = { color = "#8d99a8", size = 13 }
    time = "{count} min"
    new = "{count} new"
    empty = "Nobody has written anything yet."

    [[panels.parts]]
    kind = "say"
    text = "Write to everyone"

`menus/chat.toml` in `examples/menus` is one to copy. The key T opens it.

| Setting | Value | Without it |
|---|---|---|
| `height` | From 1 to 1000 | 200 |
| `gap` | Between two messages, from 0 to 200 | 8 |
| `channels` | The only [channels](#write-to-other-players) to show, up to 16. Each has a `channel`, which is empty for texts without one, and maybe a `label` in a small box in front, and a `color` for the label and the names. With `name_colors`, it is only for the label. | All, without labels |
| `names` | How names look: `font`, `size` and `color` | Bold, otherwise as the texts |
| `name_colors` | Up to 32 colors for the names, so that [each player has one](#a-color-for-each-player) | Names have the `color` of their channel, or else that of `names` |
| `names_above` | Whether a name stands above its text instead of in front of it | `false` |
| `own` | How the messages differ that the player wrote themselves: a `color` for the name, which comes before all others, a `fill` for a box behind the message, or both | They look as those of the others |
| `game` | How the texts look that come from the game itself: `font`, `size` and `color` | A little paler than the others |
| `time` | A text with `{count}` for the minutes since a message came, such as `"{count} min"`. In the first minute, there is none. | No times |
| `new` | A text with `{count}` for how many messages came while someone read older ones | Only the number |
| `empty` | A text for when there are no messages | Nothing |

What people wrote looks as the [`style`](#style) of the part says. Its `focused` is also for the button that leads back to the newest message, and for the line around the part while the keys move it.

It opens at the newest message. Whoever goes up stays at the same message while new ones arrive, and a button says how many:

| | Go up and down | Back to the newest |
|---|---|---|
| Mouse | Turn the wheel, or drag the bar | Click the button |
| Keyboard | Page Up and Page Down, also while writing. Or go to the part, then Up and Down. Home goes to the oldest. | End, or Enter in the part. In a field with text, Home and End move the caret. |
| Controller | Go to the part, then up and down | Lower button |

Writing something also leads back to the newest.

Nobody can look like someone else or like the game: names, texts, labels and what the game says each keep their own look, whatever someone writes, and only what people wrote has a name. So give `names` and `game` a look that texts don't have. Names and texts are never translated. Messages in Arabic start on the right, with their names.

### A color for each player

With `name_colors`, people see at once who wrote what:

    [[panels.parts]]
    kind = "messages"
    name_colors = ["#8ccfae", "#e6b873", "#6fb6ff", "#e58fb1", "#b79cf0", "#f08a5d", "#9ad65c", "#5fd0d6"]

Every player has a number, which the server gives them when they join and nobody else gets later. The engine divides it by how many colors there are, and what is left chooses the color: with 8 colors, the players 0, 8 and 16 get the first one, and 1, 9 and 17 the second. So:

- **Everyone sees the same:** a player has the same color in the game of everybody whose menu has the same list, and keeps it until they leave. Whoever joins again has a new number, and so maybe another color.
- **Two can share one:** when there are more players than colors, and also with fewer once some have left and others have come. Give the list at least as many colors as the server has places.
- **The game decides:** without the list, nothing changes. What the game itself says has no name, and so keeps its own look.
- **In a view script:** [`heard_text`](view-functions.md#heard_text) tells the same number, so a script that shows the newest texts can [choose the same color](view-scripts.md#a-color-for-each-player).

What a [muted](#the-list-of-players) player wrote is hidden, also what came before, and after they have left. It comes back when they are no longer muted. Only if they left and joined again in between, what they wrote before that stays hidden, because they have a new number.

The times come from a clock that only runs with the game, so they show minutes and not the time of day.

## The list of players

A part of the kind `players` has a row for everyone in the game. This is `menus/players.toml`:

    [[panels]]
    width = 420

    [[panels.parts]]
    kind = "players"
    columns = ["name", "score", "ready", "delay"]
    titles = ["Player", "Score", "Ready", "ms"]
    sort = "score"
    does = "mute"
    empty = "Nobody is here."

It also opens with a key:

```toml
[players]
label = "Who plays"
keys = ["P"]
request = "open players"
```

| Setting | Value | Without it |
|---|---|---|
| `columns` | From 1 to 8 different ones, from left to right | It is needed |
| `titles` | A text above each column, as many as there are columns | No titles |
| `sort` | A column, which doesn't have to be shown: the highest number comes first, and the same numbers are in the order of the names | The order in which the game has the players |
| `does` | `"mute"`: choosing a player mutes them, and choosing them again ends that | Nobody can be chosen |
| `empty` | A text for when there are no players, such as without a game | Nothing |

These are the columns:

| Column | Shows |
|---|---|
| `name` | The name. It is cut off with `…` if it is too long. |
| `delay` | How long the connection of the player takes, there and back, in milliseconds. Empty while it isn't known. |
| Any other name | What [the scripts of the game](scripts.md#players-who-write-to-each-other) set for the player: a number, a text, or `×` for `true`. Nothing for `false`, or if they set nothing. |

`name` and `delay` always mean these two, also if a script sets a column with such a name.

The person's own row has a bar at its left side. A muted player has a line through the name, or through the first column if the list has no names. Only this person gets no more texts from them; the others still do. Nobody can mute themselves.

Names and columns are shown as they are, and never translated.

## Find servers

A part of the kind `servers` has a row for each server that the game found. One of the kind `address` is a text field: Enter joins the server with the address in it. This is `menus/servers.toml`:

    [[panels]]
    width = 460

    [[panels.parts]]
    kind = "servers"
    columns = ["name", "map", "players", "delay", "state"]
    titles = ["Server", "Map", "Players", "ms", "State"]
    does = "join"
    empty = "Nobody plays nearby."

    [[panels.parts]]
    kind = "address"
    text = "Or write an address"

| Setting of `servers` | Value | Without it |
|---|---|---|
| `columns` | From 1 to 8 different ones, from left to right | It is needed |
| `does` | `"join"`: choosing a server joins it. `"favorite"`: choosing one makes it a favorite, and choosing it again ends that. | It is needed |
| `titles` | A text above each column, as many as there are columns | No titles |
| `shows` | A list of `"favorites"`, `"recent"` for those where the person was before, and `"nearby"` for those on the same network | All three |
| `other_games` | Whether servers nearby that play another game are there too | `false` |
| `empty` | A text for when there are no servers | Nothing |

These are the columns:

| Column | Shows |
|---|---|
| `name` | The name, or the address if it has none. It is cut off with `…` if it is too long. |
| `address` | The address |
| `game`, `map` | What it plays |
| `players` | How many play and how many can, such as `3/16` |
| `delay` | How long the connection takes, there and back, in milliseconds |
| `state` | What else there is to know, such as that it has a password |
| `favorite` | `×` for a favorite |

What isn't known stays empty. A server that can't be joined, such as one with another version of Isotope, is there but can't be chosen with `"join"`. Names, games and maps come from the servers: they can be false, and are never translated.

In `address`, `text` is what the field shows while it is empty. If nobody can be found there, the game says so. The field has the focus only after someone goes to it.

## Only sometimes

`when` shows a panel or a part only when something is so. `enabled_when` always shows a part, but lets people choose it only then.

| Value | Meaning |
|---|---|
| `"playing"` | A game runs behind the menu |
| `"not playing"` | None does |
| `"has save"`, `"no save"` | There is a saved game, or none |
| `"has save NAME"`, `"no save NAME"` | The same for the one with this name |
| `"alone"` | A game runs, nobody else is in it, and nobody can join |
| `"trying settings"` | A setting is only [being tried out](settings.md#settings-that-are-tried-out-first). This is for the button that keeps it. |

## Style

`[style]` holds for the whole menu. A part with its own `style` changes only what it names.

| Setting | Value | Without it |
|---|---|---|
| `size` | Of the text, from 6 to 200 | 16 |
| `font` | Of the text: a file in the folder `fonts`, without the ending. `"bold"` and `"interface"` are always there: see [Fonts](interface.md#fonts). | `"interface"` |
| `align` | Of texts, pictures and buttons: `"start"`, `"center"` or `"end"`. Texts in Arabic start on the right. | `"start"` |
| `padding` | Between the edge of a part and its text, from 0 to 200 | 6 |
| `corner` | How round the corners of boxes are: the radius, from 0 to 200 | 0 |
| `color` | Of the text, and of what shows a value | White |
| `fill`, `border` | Of the box. Texts and pictures have none unless their own `style` says so. | Dark gray, and no border |
| `focused` | `color`, `fill` and `border` of the part that the keys act on | Dark on orange |
| `held` | The same while the mouse button is down on it | As `focused` |
| `disabled` | The same for what can't be chosen now | Half as solid |

What `focused`, `held` or `disabled` leaves out stays as usual. So a menu of plain words needs only this:

    [style]
    fill = "#00000000"
    color = "#aaaaaa"
    focused = { color = "#ffffff" }

## Translations

Every text can have [translations](translations.md), and so can the names of actions, keys and choices. A menu with the setting `language` lets players choose one.

## For the engine

`Menus` in `crates/menus` keeps the open menus. It gets everything else through its interface `Context`, and returns what people did. `menus::load` reads those of a project, and `menus::check` finds what they name but the game doesn't have.

`Client` in `crates/game_client` shows them, and carries out `open`, `back`, `close`, `press`, `reset` and `keep`. The program around it does the rest:

| Function of `Client` | What it is for |
|---|---|
| `open_start_menu` | Shows the start menu. Returns false if there is none that works. |
| `take_requests` | What the program has to do now. Call it after every event and frame, because what a button does after `save` or `leave` waits for that. After something that failed, `forget_requests` leaves out the rest. |
| `ask` | For a request that comes from elsewhere, such as a script |
| `set_saves`, `set_save_picture` | The saved games to show, and their pictures |
| `tell` | Shows a text above everything, such as an error, for 6 seconds or until someone presses something |
| `is_paused` | Whether the game stands still |

During a pause, the client gives neither the session nor the server in the same program any time. Both see a clock that stands still, so they can't notice the pause.

The same happens while nobody can see the window of someone who plays alone, such as a minimized one, and music of menus stops too. The platform then calls `App::unseen` instead of `frame`. On a server, the client goes on there with everything but the picture, so the player stays in the game. A longer freeze of the whole program, such as when the computer sleeps, also doesn't count as time in a game alone.
