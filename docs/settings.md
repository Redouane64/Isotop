# Settings

A setting is something that players choose for themselves, such as the volume or how difficult the game is. The engine has some, and a game can add its own. The engine shows none of them: players see those that the [menus](menus.md) of the game name, and the engine has no words for them either.

In a game without a menu for them, people change the files of the engine's settings [by hand](projects.md#player-and-machine-settings). [View scripts](view-scripts.md#keys-settings-and-menus) can read all settings, but scripts on the server can't, because each player has their own.

## Settings of the engine

They apply at once, while the game runs, except for `player-name` and `renderer`.

| Name | What it does | Values | Usual | Stored as |
|---|---|---|---|---|
| `mouse-sensitivity` | How far the mouse turns the view | 0.1 to 20 | 3 | `mouse_sensitivity` |
| `invert-mouse` | Moving the mouse up looks down | on or off | off | `invert_mouse` |
| `controller-sensitivity` | How fast the right stick of a [controller](controls.md#controllers) turns the view. 1 is a sixth of a full turn in a second. | 0.1 to 10 | 3 | `controller_sensitivity` |
| `invert-controller` | Pushing that stick up looks down | on or off | off | `invert_controller` |
| `volume` | Changes all of the other volumes | 0 to 1 | 1 | `all` under `[volume]` |
| `volume-effects` | What happens in the world | 0 to 1 | 1 | `effects` under `[volume]` |
| `volume-music` | Music | 0 to 1 | 0.5 | `music` under `[volume]` |
| `volume-interface` | Such as the click of the use key | 0 to 1 | 1 | `interface` under `[volume]` |
| `use-hint` | Shows [the letter below the crosshair](maps.md#the-use-key) | on or off | on | `use_hint` |
| `text-size` | How much larger texts and everything else on the screen are than [the system asks for](interface.md#sizes) | 0.75 to 2 | 1 | `text_size` |
| `field-of-view` | How much of the world is in the picture, in degrees from top to bottom. 69 is 101 from side to side on a screen of 16:9. | 50 to 90 | 69 | `field_of_view` |
| `language` | Which [translation](translations.md) of the game its texts have. What a player chooses holds in every game with this language. | the languages of the game | [that of the system](translations.md#which-language-a-player-reads) if the game has it | `language` |
| `player-name` | What others call the player. The server takes only the first 32 bytes, which are as many letters in English and fewer in many other languages. It changes a name that someone else has, and chooses one for players without a name. **It counts from the next time that the player joins a game**, so a menu should say that. | any text of up to 100 characters, or none | none | `player_name` |
| `full-screen` | Fills the screen. The keys for it, such as F11, change this setting too, so the game opens the way it was left. | on or off | off | `full_screen` |
| `renderer` | What draws the picture. **It changes with the next start of the game**, so a menu should say that. | `automatic`, or the name of one in the program | `automatic` | `renderer` |

`full-screen` and `renderer` suit one computer, so they are in `machine.toml`. All others are in `player.toml`. Both files hold for all games of a person.

If the renderer that someone chose doesn't work, the game starts with the first one that does and says so in the log. `soft` is among the choices, but it can't draw in a window yet. A renderer named with `--renderer` is the only one to be tried.

## Settings of a game

`settings.toml`, next to `isotope.toml` in the [project](projects.md), has a table for each, up to 64:

    [subtitles]
    label = "Subtitles"
    usual = true

    [difficulty]
    label = "Difficulty"
    usual = "normal"
    choices = { easy = "Easy", normal = "Normal", hard = "Hard" }

    [shake]
    usual = 1.0
    from = 0
    to = 2
    step = 0.1

The name has up to 32 small letters, digits, `-` and `_`. Labels can have [translations](translations.md).

| Setting | Value | Without it |
|---|---|---|
| `usual` | What holds until the player chooses something else: `true` or `false`, a number or a text. It decides what kind of setting this is. | It must be there |
| `label` | What people read, in one line of up to 100 characters | The name |
| `from`, `to` | The smallest and the largest number | A number must have both |
| `step` | How much one press of a key changes a number | A twentieth of what is between them |
| `choices` | The only texts that it can be, up to 64, each with what people read | Any text of up to 100 characters |

A mistake stops the project from opening, with the line and what belongs there.

### Change one of the engine

A table with the name of one of the engine's settings changes it for this game. All of its settings may be left out:

    [mouse-sensitivity]
    label = "Mouse speed"
    usual = 5
    from = 1
    to = 10
    step = 0.5

`from` and `to` can only allow less than the engine does. What the player chose stays stored as it is: if it is outside, this game takes the nearest number that it allows. `usual` holds only for players who have chosen nothing. `renderer` and `language` can only have a label, because they depend on the computer and on [the translations](translations.md).

## Where choices are stored

What a player chooses of a game's own settings is in `settings.toml` in the folder of that game: `games`, and in it a folder with the name of the game and some letters, next to [`player.toml`](projects.md#player-and-machine-settings). It is never in the project.

Settings are written a second after the last change, and when the game ends. Only the lines of what changed are different then. Comments stay, and so do lines that the game doesn't know. If a program stops while it writes, the old file is still there. A file with a mistake in it is never replaced.

A value that a game's setting can't have is left out, and the log says so. In `player.toml` and `machine.toml`, it stops the game when it starts.

## Settings that are tried out first

`text-size`, `full-screen` and `renderer` could leave someone with a screen that they can't use. So a change of one of these in a menu is only tried out: it applies at once, but unless the player [keeps](menus.md#what-buttons-do) it, it goes back after 15 seconds. It isn't stored before that, so it is also gone after a crash. Changing a second one ends the first trial.

A game that offers them needs a button with `does = "keep settings"`. With [`when = "trying settings"`](menus.md#only-sometimes), it is only there meanwhile. For `renderer`, the trial only gives time to think, because the new one is first used after a restart.

## For programs

`Settings` in `crates/settings` has them all. `Settings::open` reads them, and `game_client::Client::settings_mut` gives those of a running game.

| Function | What it does |
|---|---|
| `get`, `value`, `list` | One with all that it can be, only its value, or all of them |
| `change` | For menus: tries out the ones above, and sets any other |
| `set`, `reset` | Changes one for good, or goes back to the usual value |
| `try_out`, `keep`, `trial` | Changes one for 15 seconds, stores that, and says how many seconds are left |
| `changed` | The names of those that changed since the last look. Everybody who wants to know has a `Look` of their own. |
| `update`, `save` | Lets time pass, and stores at once. The client calls both. |
