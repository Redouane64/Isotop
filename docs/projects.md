# Projects

A project is the folder that holds a game. Everything in it is text or a common media format, so it works well with Git, and it can be moved or shared as it is.

    my-game/
      isotope.toml      settings, described below
      settings.toml     what players can choose, described in settings.md
      maps/             maps, described in maps.md
      groups/           parts of maps to use again, described in maps.md
      materials/        how surfaces look, described in materials.md
      surfaces/         how steps and hits sound on them, described in materials.md
      models/           Blender and glTF files, described in models.md
      textures/         pictures, described in assets.md
      sounds/           recordings, described in assets.md
      music/            music, described in assets.md
      fonts/            letters to write with, described in interface.md
      scripts/          entity types, described in scripts.md
      item-scripts/     what items do in the hand, described in item-scripts.md
      view-scripts/     displays on the screen, described in view-scripts.md
      menus/            screens with buttons and the like, described in menus.md
      controls/         actions and their usual keys, described in controls.md
      texts/            translations, described in translations.md
      packages/         the work of others that the game uses, described in packages.md
      .gitignore        leaves out logs and Blender's backups
      .gitattributes    lets Git convert line ends between systems

A missing folder counts as an empty one, because Git does not keep empty folders.

## Commands

The [command line](commands.md) offers these:

| Command | Input | What it does |
|---|---|---|
| `list-projects` | | Lists the folders of your projects, also of those with mistakes |
| `create-project` | `folder` and `author`; `name` and `license` if wanted | Creates a project with a map to walk around in |
| `copy-project` | `from` and `folder`; `name` if wanted | Makes a new project with the files of another one. [`copy-from-project`](commands.md#copy-from-another-project) copies only some files into a project that exists. |
| `check-project` | `folder` | Checks the settings, the folders and that the start map exists, and warns about mistakes in [menus](menus.md), [keys](controls.md) and [scripts](scripts.md#mistakes), materials without their texture, [surfaces](materials.md#surfaces-for-sounds-and-effects) without their sounds, missing [translations](translations.md), [names](#upper-and-lower-case), [Blender files](models.md#from-blender) that need to be imported, [fonts](interface.md#fonts) that the game leaves out because of their names, and settings without `engine` |

`folder` is the name of the project's folder, never a path. The folder that holds the projects is the current one, or the one after `--workspace`: `isotope-editor --workspace examples check-project --folder last-train`.

Creating needs a folder name that nothing has yet, so it never changes existing files. If it can't finish, it removes what it made. The name of the game is the name of the folder unless given. The license is "All rights reserved" unless given, because only the author can decide what others may do. Choose one such as `MIT` or `CC-BY-4.0` if others may reuse the project.

`check-project` does not know the names of cameras. Playing the game checks them. [`compile-map`](maps.md) finds more mistakes in a map. Both say so if a project still has the folder `weapons` from older versions, which is no longer read: [item scripts](item-scripts.md) do its work.

### Upper and lower case

Windows and macOS also find `Brick.png` by the name `brick.png`, and Linux does not. So that a game works everywhere, Isotope finds a file only by its exact name, on every system. `check-project` warns when a map, a group, a material, a model or the settings name a file whose real name has other upper and lower case letters. It also lists maps, groups and materials that it can't read, because it can't check the names in them. It does not look into scripts.

## Play it

    isotope-game --project my-game
    isotope-server --project my-game

To give it to others, [export it](export.md). Without `--project`, both play the map that is built into them. Whoever joins a server without having its map can [download the project from it](multiplayer-security.md#downloads). Start the server with `--downloads 0` if you don't want to give it away.

With `--cheats`, the server lets every player [cheat](multiplayer-security.md#cheats), such as to try out a map. [Servers](servers.md) explains its other options and the file for them.

To stop the server, press Ctrl+C, or send it `SIGTERM` on Linux and macOS. It then tells its players, whose games end at once with that reason. Don't just close its window on Windows, because that can end it before it tells them.

## Project settings

`isotope.toml` is [TOML](https://toml.io):

    format = 1
    name = "My game"
    version = "0.1.0"
    author = "Ada Lovelace"
    license = "MIT"
    start_map = "maps/start.map"
    modules = []

    [models.character]
    triangles = 8000

    [model_types]
    "models/guard.glb" = "character"

| Setting | Value |
|---|---|
| `format` | Always 1. A later version of Isotope that changes this file will raise it. Keep it first, so that an older version can say what is wrong. |
| `name`, `author`, `license` | One line of up to 100 characters |
| `version` | Three numbers |
| `start_map` | The map that opens first: a file in `maps`, written with `/` on every system, of at most 64 bytes |
| `modules` | Engine modules that the game can't run without. A program that lacks one refuses to open the project. May be left out. |
| `icon` | The icon of the [exported game](export.md) and of its window: a square PNG file of the project, such as `"icon.png"`, with 32, 64, 128, 256, 512 or 1024 pixels on each side. May be left out. |
| `engine` | The oldest version of Isotope that can use the project, as three numbers. An [exported game](export.md) and a [package](packages.md) must have it, and `check-project` warns without it. `create-project` writes the version that made the project. |
| `packages` | A table with the [packages](packages.md) that the project needs and their exact versions, such as `wood = "2.0.1"`. [`install-package`](packages.md#use-one) writes it. May be left out. |
| `cameras` | The cameras that players can choose from with V, or [another key](controls.md): `first_person`, `follow` behind the player, and `shoulder`, which is closer and to the right. The game starts with the first one, so `["follow"]` is third person only. A module can add others. It is first person only unless given. |
| `language` | The language that the game is written in, such as `"en"`, for a game with [translations](translations.md). May be left out. |
| `start_menu` | The [menu](menus.md) to show before any game runs, without the folder and the ending. `examples/menus` has some [to start from](menus.md#start-from-the-example). Without it, the start map opens at once. |
| `crash_question` | `false` keeps the engine from telling players that the game crashed earlier and [asking whether to show the report](export.md#what-players-can-do). The log names the report anyway. |
| `play` | [What holds while a map is open](#choices-for-all-maps-or-one). May be left out. |
| `maps` | The same for single maps. May be left out. |
| `texture_size` | Largest width and height of a texture in a map, in pixels, from 1 to 2048. [Larger ones are reduced](assets.md#textures). It is 2048 unless given. |
| `models` | Detail budgets, described below. May be left out. |
| `model_types` | [What each model is for](#model-types). May be left out. |

### Choices for all maps or one

The engine has no menus and no gameplay of its own. The project says which of its files to use, and each map can have others:

    start_menu = "main"

    [play]
    pause_menu = "pause"
    controls = "usual"

    [maps."maps/race.map"]
    pause_menu = "race-pause"
    controls = "driving"
    view_scripts = ["lap-times"]

| Setting | Value |
|---|---|
| `pause_menu` | The menu that Escape opens. Without it, Escape only frees the mouse. |
| `loading_menu` | The menu to show while the map loads. Without it, a plain bar shows how far that is. |
| `controls` | The [actions and their usual keys](controls.md). Without it, the keys are those of the engine. |
| `view_scripts` | The only [view scripts](view-scripts.md) to run. Without it, all of them do. |
| `crosshair` | `false` hides the crosshair of the engine, for a map without anything to aim at, or for a view script that draws another one |
| `use_hint` | `false` hides the letter that shows what the use key reaches. Players can turn it off too. |
| `debug_view` | `false` keeps F3 from showing players [how long frames take](performance-view.md) and [how good the connection is](network-view.md). A game can still show both with a key or button of its own. |

The first four are names of files in [`menus`](menus.md), [`controls`](controls.md) and `view-scripts`, without the folder and the ending. What a map doesn't choose comes from `[play]`.

### The console

An exported game has a [console](console.md) only if `isotope.toml` has the table `[console]`. [Its settings](console.md#in-an-exported-game) say what people can do there.

### Model budgets

Each kind of model has a budget. A project can change any of these numbers, up to the hard limit:

| Table | `triangles` | `texture_size` | `bones` |
|---|---|---|---|
| `[models.small_prop]` | 1500 | 512 | 16 |
| `[models.character]` | 5000 | 1024 | 64 |
| `[models.held_item]` | 5000 | 1024 | 64 |
| `[models.large_object]` | 10000 | 1024 | 64 |
| Hard limit | 50000 | 2048 | 128 |

`texture_size` is the width and height in pixels. The hard limit is part of the engine, and no setting changes it. [Keeping models light](architecture.md#keeping-models-light) explains why.

### Model types

`[model_types]` says which budget a model has: `small_prop`, `character`, `held_item` or `large_object`. A model that it does not name is a `small_prop`, except for `models/player.glb`, which is a `character`. [`reduce-model`](models.md#heavy-models) uses the type of the new file, or of the old one if only that is named.

## Player and machine settings

These are not part of a project, so sharing one reveals nothing about you, and a project from a stranger can't change them. Both files are optional.

| File | Holds | Settings |
|---|---|---|
| `player.toml` | What a person likes, on any computer | `mouse_sensitivity`, `invert_mouse`, `controller_sensitivity`, `invert_controller`, `use_hint`, `text_size`, `field_of_view`, `language`, `player_name`, and under `[volume]` `all`, `effects`, `music` and `interface` |
| `machine.toml` | What suits one computer | `full_screen`, and `renderer`: `gl`, or `soft`, which can only save pictures. Without it, or if it doesn't work, the game takes the first that does. `blender` is the Blender that [imports models](models.md#from-blender): the full path of the program or its folder. Without it, the editor [looks for one](models.md#blender-files). |

[Settings](settings.md#settings-of-the-engine) says what each does, and which values it can have. The game writes to these files when a player changes a setting in it. A setting that doesn't belong there, or a wrong value, stops the game from starting.

They belong in `%APPDATA%\Isotope` on Windows, `~/Library/Application Support/Isotope` on macOS and `~/.config/isotope` on Linux, or in `isotope` under `$XDG_CONFIG_HOME` if that is set. The Isotope Editor reads `renderer` for its pictures, and uses no other then. It also reads `blender`. The folder `games` in it has what belongs to one game, such as [the keys that a player changed](controls.md#what-players-change), [its own settings](settings.md#where-choices-are-stored) and [saved games](saves.md). `servers` has the same for [games that came from a server](multiplayer-security.md#downloads). The [logs](commands.md#logs-and-crash-reports) are there too.

Write paths of Windows in single quotes, because `\` has a meaning in others:

    blender = 'C:\Program Files\Blender Foundation\Blender 5.3\blender.exe'

## Mistakes

A mistake stops the project from opening. The error names the file, the line and what belongs there:

    isotope.toml, line 14: invalid value: integer `90000`, expected a whole number from 1 to 50000

A project can come from a stranger, so its settings, its start map and the standard folders may not lead outside it, neither with `..` nor through a link. `check-project` does not look for links deeper inside the folders. [Loading a file](assets.md) through one that leads outside fails.

This also holds while another program on the same computer swaps files for links. A file is opened by its place in the project folder, with the library `cap-std`, and the system refuses to leave the folder on the way. Commands write in the same way. In Rust, `assets::Folder` does this for everything that reads or writes in a project. Only the project folder itself is trusted to stay where it is.

## For programs

`project::open` takes the folder and the names of the program's modules, and returns the settings and the contents of any map by name.

`project::open` refuses a project with [packages](packages.md). `packages::open` also takes the endings of the program's scripting languages, and finds them.

`project::open_from` does the same with a [source](assets.md#where-assets-come-from) instead of a folder, such as files built into the program, and with a list of packages. Every file has the same name there as in the folder. A file of the project replaces one of a package. Scripts are those of the project first, and then those of each package.

    let files = Embedded(&[("isotope.toml", SETTINGS), ("maps/start.map", MAP)]);
    let project = project::open_from(Box::new(files), vec![], &modules)?;

`content::Maps` reads the maps of a project, or the built-in ones without a project. `project::commands` returns the commands, which work in the folder of the `Workspace` that the program puts in the command context. Its `write_new` saves the output of a command safely.
