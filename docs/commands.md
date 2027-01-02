# Command line

`isotope-editor` does everything the Isotope Editor can do. Except for `play-map` and `join-play-map`, its commands open no window and need no graphics card, so they also work on servers, in scripts and for coding agents. Agents can also [connect to it](agents.md) through MCP, for which they start `isotope-editor --agent`, and `isotope-editor --edit my-game` opens [the window](editor.md), which shows a map while it changes.

In this repository, write `cargo run -p isotope_editor --` instead of `isotope-editor`.

The [command reference](command-reference.md) lists all commands with their inputs and results.

## From an empty folder to a picture

[Make your first game](getting-started.md) goes on from here to a finished game.

    isotope-editor create-project --folder my-game --author "Ada Lovelace"
    isotope-editor check-project --folder my-game
    isotope-editor compile-map --folder my-game
    isotope-editor run-game --folder my-game --moves '[{ "to": [4, 2] }]'
    isotope-editor screenshot --folder my-game --output my-game/start.png

Then play it with `isotope-game --project my-game`, or `isotope-editor play-map --folder my-game`.

| Command | What it does |
|---|---|
| `create-project` | Creates a project with a map to walk around in |
| `list-projects` | Lists the folders of your projects |
| `check-project` | Checks its settings, its folders and that the start map exists, and warns about wrong upper and lower case in names, [mistakes in scripts](scripts.md#mistakes), [Blender files](models.md#from-blender) that need to be imported, and settings without `engine`, which an export needs |
| `list-maps`, `read-map` | List the maps of a project, and show the numbered lines of one. Those of [packages](packages.md) can only be read. |
| `list-things`, `find-in-map` | Say [what is in a map and what is where](#ask-what-is-in-a-map), as data |
| `create-map`, `edit-map` | Add a map, and [change the lines of one](#change-a-map) |
| `change-things` | [Changes things of a map by name](#change-things-by-name): their values, place and size, and makes, links, copies and deletes them |
| `undo-map`, `redo-map` | Take back what `edit-map`, `change-things` and `place-group` did, and make it again |
| `list-files`, `read-file` | List the other texts of a project, such as menus, settings and scripts, and show the numbered lines of one. `list-files --map maps/start.map` lists only those that this map uses. |
| `write-file`, `write-files`, `edit-file`, `delete-file` | Add or replace one of them or several at once, [change its lines](#change-menus-settings-and-scripts), or delete it, which needs `--confirm`. `delete-file` also deletes maps, groups, pictures and imported models. |
| `rename-file`, `copy-file` | [Give a map, a group or one of these texts another name](#rename-copy-and-delete), or copy it |
| `copy-from-project`, `copy-project` | [Copy files from another project](#copy-from-another-project) beside this one, or a whole project under a new name |
| `undo-file`, `redo-file` | Take back what the first three did, and make it again |
| `list-groups`, `save-group`, `place-group` | List the [groups](maps.md#groups) of a project, save lines of a map as one, and [add one to a map](#use-a-part-of-a-map-again) |
| `list-entity-types`, `list-materials` | List what a map can use: types of entities with their script, their properties and what these allow, and the names for `texture`, also those of the project's own scripts and files. [Agents that connect](agents.md#what-an-agent-can-do) can also get small pictures of materials. |
| `list-scripts` | Lists the scripts that a map uses, each with its entities, the view scripts that run on it, the scripts that it doesn't use, and those with mistakes |
| `write-definitions` | Writes `isotope.d.luau` into a project, from which [code editors learn the functions](scripts.md#in-a-code-editor) that scripts can call |
| `list-assets` | Lists the materials, textures, models, sounds and music of a project, [where each comes from and whether anything uses it](#find-unused-and-missing-files). With `--kind model`, it also says how large each model is and how it compares with its limits, and with `--kind sound` or `music` how long each lasts. |
| `list-texts` | Lists the texts that players read, with their [translations](translations.md#find-what-is-missing), and which are missing |
| `show-guide` | Shows the guide for `--topic getting-started`, `commands`, `maps`, `materials`, `scripts`, `item-scripts`, `view-scripts`, `menus`, `controls`, `settings`, `translations`, `saves`, `projects` or `export`, or all `script-functions`, `item-functions`, `view-functions`, `entity-types` or `map-statements` |
| `compile-map` | Builds a map with its light, says what is in it, which lines make many shapes and how long that took, and lists what does not work in it, such as [models](maps.md#models) whose file is missing, or [wrong names in scripts](scripts.md#mistakes). `--quality preview` is coarse but much faster, also for `screenshot`. It writes no file to the project. The [cache](assets.md#the-light-of-maps) of this computer keeps the light, so the game opens the map faster. |
| `run-game` | Plays a map with the [moves](#moves) you give, faster than real time, and says where the player was after each and [what happened](#what-happened-in-a-game). `--start '{ "position": [4, 2, 1.6], "facing": 90 }'` puts the eyes of the player there instead of at a player start, if there is room. [Several players](#test-with-several-players) can play together. `screenshot` has the same input. |
| `replay-game` | Plays a [recorded game](recordings.md#play-it-without-a-window) again and says from when on it is different, if it is. `--must-match` fails then. |
| `measure-game` | Plays a map with the same input and says [where the time and the memory go](#where-the-time-goes): how long each module needs for a frame, what was drawn, which frames were the slowest, and how good the [connection](#a-bad-connection) was |
| `play-map` | Opens a window where a person [tries out a map](editor.md#try-out-the-map), also with `--start`. [Several people can play](#several-players), also with a bad connection. It is only on the command line, not for agents that connect, who have `run-game`. |
| `screenshot` | Saves a picture of a map as a new PNG file, in any `--size`, from the first spawn or from any `--position`, `--facing` and `--pitch`, or with a `--camera` of the game. It can [play the map first](#pictures-of-a-game-that-plays) and take several pictures. [Scrolling materials](materials.md) and [models that play an animation](maps.md#models) move with `--time`. `--language` shows texts in a [language](translations.md) of the project. `--show` draws [what is invisible](#pictures-with-debugging-shapes), such as collision. It also says how much of the map it had to draw, as `visible_areas` and `drawn_triangles`. |
| `screenshot-menu` | Saves a [picture of a menu](#pictures-of-a-menu) as a new PNG file |
| `try-menu` | [Presses buttons in menus](#press-buttons-in-menus) without a window, and says what each does and which map it starts |
| `show-view` | Shows an agent [what the person sees](agents.md#show-an-agent-what-you-mean) in the window of the editor, and the lines of the map there. It works only for agents that connected, while the window has the project open, not on the command line. |
| `show-in-view` | Lets an agent [show the person something](agents.md#let-an-agent-show-you-something) in the window of the editor: it selects things, moves the camera to them and says a few words. It changes no file, and works only where `show-view` does. |
| `screenshot-model` | Checks a [model](models.md) of a project and saves a picture of it as a new PNG file, from any side with `--facing` and `--pitch`, nearer with `--zoom`, in any `--size`, and in the middle of an animation with `--animation` and `--at`. `--hitboxes` shows and lists its [hitboxes](models.md#hitboxes) |
| `import-models` | Makes [models from the Blender files](models.md#from-blender) of a project that are new or changed, or only from one with `--model`. Without it, a file that changed in the last 5 seconds is `skipped`, because someone may still be writing it. |
| `reduce-model` | Makes a lighter copy of a [heavy model](models.md#heavy-models), within the limits of its type, and gives the numbers before and after |
| `build-package` | Packs a project into one new [`.package` file](packages.md#build-one), to share it |
| `inspect-package` | Says what a [package](packages.md#inspect-one) is, what it needs, which files are in it and what is wrong with them, without unpacking it |
| `export-game` | Makes a [program that people can play](export.md) of a project, for Windows, Linux or macOS, or its server |
| `install-package`, `remove-package`, `list-packages` | Put a [package](packages.md#use-one) from a file or a Git repository into a project, take it out again, and list those that are there. Installing one that needs others and removing one that is still used need `--confirm`. |
| `find-package-versions` | Ask [a Git repository](packages.md#from-a-git-repository) which versions of a package it has. |
| `show-crash-reports` | Says where the [crash reports](#logs-and-crash-reports) of the editor are. `--open` also opens their folder. |
| `connect-claude-code` | [Connects Claude Code](agents.md#connect-it-once) with the editor, once for all projects. It is only for people, not for agents that connect. |
| `show-agent-setup` | Shows what other coding agents need in their settings for that, and the line that connects Claude Code. It is only for people too. |
| `show-licenses` | Shows the [licenses](#licenses) of everything in this program |
| `list-commands` | Lists every command of this program, with all inputs and results |

`isotope-editor COMMAND --help` explains one command. Without `--folder`, `compile-map`, `run-game` and `screenshot` use the engine's own map, `room`. `--map machines` is another, with a door, a lift and buttons, and `--map lights` shows sunlight, lamps and spotlights.

## Ask what is in a map

    isotope-editor list-things --folder my-game --kind entity --type door
    isotope-editor find-in-map --folder my-game --at '[4, 2, 1]'
    isotope-editor find-in-map --folder my-game --from '[4, 2, 1]' --toward '[0, 0, 3]'
    isotope-editor find-in-map --folder my-game --box '[[0, 0, 0], [4, 4, 3]]'

- `list-things` finds things by what they are. `--kind`, `--type`, `--name`, `--material`, `--lines`, `--inside` and `--belongs-to` can be combined. `--kind shape` stands for every solid shape, and `--kind model` finds the [models](maps.md#models).
- Each thing has its line, its values, and its `bounds`, `middle` and `size` after it was turned. Entities also have the lines of their shapes, what they refer to, what refers to them, and their problems. What is empty is left out.
- `--details` adds what counts for everything that the lines don't say.
- It lists 200 things at most, or fewer if they are long. `next` is the `--skip` for the rest.
- `find-in-map` finds things by where they are. `--at` says what a point is in, the floor below, what is above, how far it is to something solid in six directions, whether a standing player fits there with the feet at that point, and the 10 nearest things.
- `--from` with `--toward` or `--direction` says what a straight line meets, in order, with the point, the distance, the side and the material. It goes on behind solid things. `is_solid` is false for water, ladders, forces, the areas of entities and models with `solid none`. A model counts from the first to the last place where the line meets what people see of it, and has no side and material here. Parts that light gets through, such as panes, wire and leaves with holes, count only if the model has no others. So the line goes through the gaps of a chair, although players bump into a [shape around it](maps.md#models): use `--at` or `--box` for that. With `--toward`, it ends there, so no hit means that nothing solid to look at is in the way.
- `--box` says what is in a space.
- Shapes and models of entities, such as doors, count where the map puts them, and name their `entity`.

## Change a map

    isotope-editor read-map --folder my-game --map maps/start.map --contains light
    isotope-editor edit-map --folder my-game --map maps/start.map --revision 5f0c21d3a9b4e876 --edits '[
        { "line": 5, "remove": 1, "insert": ["light at 0 0 2.8  radius 10"] },
        { "line": 9, "insert": ["box min 1 1 0  max 2 2 1  texture crate"] }
    ]'
    isotope-editor undo-map --folder my-game --map maps/start.map

- `--contains` shows only the lines with that text in them, whether in capital or small letters. It is searched as it is written, so several words only match next to each other. If no line is shown, `none_because` says which file and lines were searched: without `--map`, that is the map that opens first.
- `read-map` gives the `revision`, which names this version of the map. `edit-map` refuses to work on any other, so nobody overwrites what someone else just changed. It returns the next revision.
- An edit removes lines from `line` on, puts others there, or both. All numbers are those of the version that was read, also with several edits at once.
- If the map would have a mistake, nothing changes, and the error shows the wrong line. All other lines stay exactly as they were, with their comments.
- `warnings` lists new problems with entities, textures and models, such as a button whose target does not exist, and `solved` those that are gone. Only the first 20 with entities are compared. `compile-map` also finds holes, flickering shapes and mistakes in scripts.
- `inserted` says where the new lines are now.
- `--only-try` changes nothing. The answer is the same, and its `preview` has the lines that would go and those that would come, with their numbers. `place-group` can do this too.
- `undo-map` also works after the program was started again. It refuses if the map was changed in another way since, such as in a text editor.
- The last 100 versions of each map, up to 64 MiB, are in the folder `.isotope` of the project, which Git ignores. It can be deleted at any time; then nothing can be undone.

## Change things by name

    isotope-editor change-things --folder my-game --map maps/start.map --steps '[
        { "names": ["hall"], "grow": [0.5, 0, 0] },
        { "names": ["hall"], "side": "-y", "set": { "texture": "crate" } },
        { "names": ["bell"], "link": { "to": "hall" } }
    ]'

This makes the door `hall` half a metre wider, gives it another material on one side, and lets the button `bell` open it. The steps are made in their order as one change, so one `undo-map` takes all of them back. If one fails, nothing changes, and the error names the step.

Each step chooses things in one way:

| Input | What it chooses |
|---|---|
| `names` | All entities with these names, and their shapes and models |
| `lines` | What is on these lines of the map. This needs the `revision` from `read-map`. The numbers stay those of that version, whatever earlier steps did. |
| `paths` | The [paths](maps.md#paths) with these names |
| `new` | What an earlier step made or changed. The first step is 0. |

`parts` says `entity`, `shapes` or `both` if only a part of the chosen entities is meant. It is seldom needed. Then the step does one thing:

| Input | What it does |
|---|---|
| `set` | Gives values by their names, such as `{ "speed": 3, "texture": "crate" }`. A value goes to the entity if its type has one like that, and to its shapes otherwise. `null` takes a value out. A new `name` also changes the shapes of the entity and the links to it. With `side`, such as `"+x"`, it sets the `texture`, `tile` or `shift` of that side. |
| `move` | Moves by metres along x, y and z |
| `rotate` | Turns by `degrees` around an `axis`: `"x"`, `"y"`, `"z"` or a direction |
| `scale` | Makes it as many times as large, with one number or three |
| `resize`, `grow` | Gives a new size in metres, with `null` for what stays, or adds metres to the size. `keep` names the sides that stay where they are, such as `["-z"]`. Otherwise the middle stays. |
| `copy` | Puts `count` copies there, each `by` metres further. Their entities get free names. |
| `delete` | Removes it, if `true` |
| `hollow` | Makes a room of a box, with walls this thick |
| `cut` | Cuts shapes in two across an `axis`, in the middle or at the point `through`. `keep` can be `front`, the part where the axis points, or `back`. |
| `make_entity` | Makes an entity of the shapes, with a `type`, and a `name` and `values` if you like |
| `add_to`, `release` | Gives the shapes to the entity with this name, or back to the world. An entity that needs shapes and loses the last one goes. |
| `link` | Lets the entity activate the one called `to`. `property` is only needed if its type has several for links. |
| `points` | Changes the points of a path, one after another: see [below](#change-a-path) |
| `lay` | Lays rails, a road or a tunnel along a path: see [below](#change-a-path) |
| `put_on` | Puts trains and stops on a path, such as `{ "path": "rails" }`: see [below](#change-a-path) |
| `add` | Adds things at the end of the map, and chooses nothing: whole lines, or such as `{ "kind": "light", "values": { "at": [0, 0, 2.8], "radius": 8 } }` and `{ "kind": "entity", "type": "relay", "values": { "name": "later" } }` |

- `rotate` and `scale` keep the middle in its place, or the point `around`. A single model turns and grows around its origin instead of its middle. With `"axes": "own"`, x, y and z are those of a single shape or model that is turned.
- The answer has the `revision`, `warnings` and `solved` of `edit-map`. Also, `steps` has the lines that the things of each step have now, `lines` what the first 100 changed and new lines say, and `gone` the first 100 lines that were deleted.
- A [model](maps.md#models) can do all that shapes can, except `hollow`, `cut` and `side`. It only grows evenly, so use `scale` with one number. `set` changes its file with `model`, and `add` places one: `{ "kind": "model", "values": { "model": "furniture/chair", "at": [1, 2, 0] } }`.
- `--only-try` changes nothing and gives the same answer.
- What [follows a path](maps.md#rails-roads-and-tunnels) moves and turns only together with the path, and can't be cut or scaled. `set` changes its values.
- Use `edit-map` to write lines yourself, such as many new shapes with comments.

### Change a path

    isotope-editor change-things --folder my-game --map maps/start.map --steps '[
        { "add": ["path rails  at 0 0 0  at 20 0 0  at 20 20 0"] },
        { "paths": ["rails"], "points": [
            { "radius": { "point": 2, "radius": 8 } },
            { "add": { "at": [40, 20, 2] } }
        ] },
        { "paths": ["rails"], "lay": { "set": "rails", "width": 3, "materials": { "metal": "concrete" } } }
    ]'

`points` has any number of these. The first point is 1, and each change counts the points as the one before left them.

| Change | What it does |
|---|---|
| `{ "move": { "point": 2, "to": [20, 5, 0] } }` | Puts a point elsewhere |
| `{ "radius": { "point": 2, "radius": 8 } }` | Gives the bend there this radius. `null` makes it as large as fits. |
| `{ "add": { "at": [10, 0, 0], "after": 1 } }` | Adds a point after this one. 0 is before the first, and without `after` it goes to the end. |
| `{ "remove": { "point": 3 } }` | Takes a point out |

- If a bend doesn't fit, nothing changes, and the error says which radius would.
- `set` with `"closed": true` closes a path, and `null` opens it. `"path": "metro"` renames it, also in everything that follows it, and in trains and stops.
- `copy` and `delete` take what follows the path along.
- `lay` adds the lines of a `set` after the path: `rails`, `road`, `tunnel`, or a [group of the project](maps.md#your-own-sets-for-paths) such as `groups/fence.group`. `width` is from the left to the right side of all of it. `materials` replaces materials of the set by others. `height` is how far above the path all of it lies, in metres, and 0 unless given. The sets are made for a path on the ground: the rails are 0.2 high, so `"height": -0.2` is for a path along their tops.
- **Two paths that share a track**, as at a [switch](maps.md#switch-tracks), get its rails only once: where a path is the same as another one that leads the same way and has the same lines already, `lay` leaves them out, and writes `from` and `to` for the rest. So nothing flickers there, in whichever order the paths get their rails. Where the tracks part, their rails and sleepers still cross, and `compile-map` may list that.
- `put_on` moves and turns the shapes of an entity to the nearest place on a `path`, and gives the entity that `path`. They stand on what lies there, such as rails, or `height` metres above the path. A `stop` gets its place on the path. [An example](maps.md#trains-on-paths) goes from the path to a train that rides.
- `compile-map` says where a train would go through a wall.

## Change menus, settings and scripts

    isotope-editor write-file --folder my-game --file menus/main.toml --lines '[
        "[[panels]]", "[[panels.parts]]", "kind = \"button\"", "text = \"Play\"", "does = \"play\""
    ]'
    isotope-editor read-file --folder my-game --file menus/main.toml
    isotope-editor edit-file --folder my-game --file menus/main.toml --revision 5f0c21d3a9b4e876 --edits '[
        { "line": 4, "remove": 1, "insert": ["text = \"New game\""] }
    ]'
    isotope-editor undo-file --folder my-game --file menus/main.toml

These work as the commands for [maps](#change-a-map) do, with revisions and with the same kept versions.

- They reach `isotope.toml`, `settings.toml`, the `.toml` files directly in `menus`, `controls`, `texts`, `materials` and `surfaces`, and the files directly in `scripts`, `item-scripts` and `view-scripts`. They change nothing else, and no links.
- `read-file` also shows the files of packages, and names the `package`. They can't be changed. To replace a script of a package, make one in the project that defines the same type. For other files, make one with the same name.
- `write-file` makes a new file without a `revision`. With one, it replaces all lines of that version.
- `write-files` does the same for up to 50 files in one call: `--files '[{ "file": "menus/chat.toml", "lines": ["…"] }, { "file": "view-scripts/chat.luau", "lines": ["…"], "revision": "5f0c21d3a9b4e876" }]'`. It checks all of them before it writes the first, and if one is refused, none is written. `warnings` is about all of them together, so a menu and the script that it names can come in one call. `undo-file` takes back each replacement by itself.
- What the game could not read is refused, with the line and what belongs there. Scripts run once in their sandbox for this. Of `texts`, only the TOML format is checked so far.
- `warnings` lists what doesn't work yet, such as a button that opens a menu that is still missing, and what the change broke in other files. So the files can be made in any order.
- `isotope.toml` can't be deleted, and a change after which the project would not open is refused. If someone broke it in a text editor, these commands still work, so that they can repair it.
- `delete-file` needs `--confirm`. `undo-file` brings the file back. Making a new file is not a step that can be undone.

## Rename, copy and delete

    isotope-editor rename-file --folder my-game --file maps/start.map --to maps/hall.map
    isotope-editor copy-file --folder my-game --file groups/table.group --to groups/desk.group
    isotope-editor delete-file --folder my-game --file maps/old.map --revision 5f0c21d3a9b4e876 --confirm

- They take maps, groups and all files that `list-files` lists, except that `isotope.toml` and `settings.toml` always have these names. The new file is in the same folder, and never replaces another one.
- After `rename-file`, `isotope.toml` and the menus name the new file. `changed` lists those that were changed, and `undo-file` can take back each of them. The versions for undo come along, unless there was once another file with the new name: `keeps_history` says so. To take the whole change back, rename the file back.
- `mentions` lists the places in maps, groups and scripts that say the old name. Some may mean something else, so nothing there is changed. For a material, this is the first line of each map that uses it.
- `delete-file` refuses the map that opens first. `undo-map` brings back a map, and `undo-file` everything else.
- `delete-file` also deletes what commands make without keeping versions: any PNG file of the project, such as a picture from `screenshot`, and a model in `models` that `import-models` made. They need no `revision`, and nothing brings them back, so look at `warnings` for what used them. It never deletes `isotope.toml`, the map that opens first, the `icon` of the game, Blender files, a model that someone exported by hand, sounds, folders, links, files of packages, or anything in `.isotope` and `.git`: the project would not open without the first three, and no command could make the others again.

## Copy from another project

    isotope-editor copy-from-project --folder my-game --from menus --files '["menus/chat.toml", "view-scripts"]'
    isotope-editor copy-project --from my-game --folder my-game-2 --name "My Game 2"

- `copy-from-project` copies files, or folders with everything in them, from the project `from` into the project `folder`, under the same names. Both are folders beside each other. Any kind of file can come along, also textures, sounds and models. `warnings` lists what does not work yet in this project, such as a menu that names a script that was not copied.
- It checks everything first and then copies all or nothing: if it fails while it writes, the new files go away and the replaced ones get their old contents back. A file that is there already stops the copy. With `--replace`, it is replaced, and nothing brings the old one back afterwards, also not `undo-file`. The files to replace have at most 256 MiB together.
- `copy-project` makes a new project with all files of another one, and never changes an existing folder. `--name` gives the new game another name.
- Some things are never copied, so that a copy gives away nothing of a [server](servers.md#settings) or of Git:

  | Never copied | Because |
  | --- | --- |
  | `logs`, directly in the project | It belongs to that copy of the project |
  | Files and folders whose names start with a dot, anywhere, such as `.git` and the versions for undo in `.isotope` | The same. `copy-project` takes `.gitignore` and `.gitattributes` of the project along |
  | `server.key`, `bans.toml` and `server.toml`, anywhere, in upper or lower case | They hold the key of a server, the addresses that it bans, and its passwords. Keep passwords in no file with another name |
  | Links, to files and to folders | They could lead to one of the above. They are never followed |
  | What is no file or folder, and names that not every system can have, such as `a:b` | They can't be copied |

- Asking for one of these by name is an error. In a folder, they are left out, and `warnings` says which and why, except for names that start with a dot. `copy-project` has `warnings` too. `copy-from-project` also never copies `isotope.toml`, and empty folders are left out.
- Nothing leaves the folder with the projects: names with `..`, full paths and links are refused, in the project that has the files and in the one that gets them.
- With `--name`, `copy-project` refuses an `isotope.toml` of more than 64 KiB.
- One copy has at most 2000 files and 256 MiB, and folders at most 8 deep.
- `read-file` also shows the lines and the revision of a group.

## Pictures of a menu

    isotope-editor screenshot-menu --folder my-game --menu main --output my-game/main.png --size '[800, 600]' --focus 2

- `--focus` says which of the things that people can choose has the focus, counted as the Tab key goes through them.
- Behind the menu is a plain color. It has three example saved games, a few example servers and, in a part of the kind `messages`, a few example messages. `--playing=false` leaves the messages out, as before anyone wrote something. Settings and keys have the values that the game chose, whatever you changed for yourself.
- [Parts that are only there while playing](menus.md#only-sometimes) are shown with `--playing`. A `pause_menu` has them by itself, unless `--playing false` hides them.
- To see a menu over the game itself, such as a pause menu over the map, give [`screenshot`](#pictures-of-a-game-that-plays) a `--menu`.

## Press buttons in menus

`run-game` and `screenshot` can't use menus. `try-menu` can, without a window, to see whether each button does what it should:

    isotope-editor try-menu --folder my-game --press '["Play", "Escape", "Go on"]'

- It begins with the `start_menu` of `isotope.toml`, or with another one: `--menu pause`. As in pictures, a `pause_menu` is open while a game runs, and `--playing` says so for others.
- `--press` has the texts of up to 100 buttons as the player reads them, each pressed in its turn as with Enter. Example saved games have names such as `"Example 1"`. If a button asks a question first, press its answer next. Of two buttons with the same text, the first is pressed.
- `"Escape"` presses that key. It goes back, or opens the `pause_menu` while a game runs.
- `first` says what is on the screen at the beginning, and `then` the same after each press: whether a game is `playing`, the open `menus` with the one on the screen last, and the `buttons` that can be pressed there.
- `requests` has [what the button asked for](menus.md#what-buttons-do), such as `open options`. Menus open and close as in the game. Everything else, such as saving, joining a server or changing settings, is only listed, and not done.
- After `play`, `starts` has the map. If that is missing or has a mistake, the command fails and says why. Otherwise it goes on as if the game ran, and after `load` too. `run-game` shows what happens in the map.
- A text that is on no button is an error, which lists those that are. Settings, keys, text fields and lists of players or servers can't be used.

## Find unused and missing files

    isotope-editor list-assets --folder my-game --kind texture --contains brick

- `--kind` is `material`, `texture`, `model`, `sound` or `music`, and `--contains` a part of the name, in upper or lower case. Without them, it lists everything directly in those folders, of the project and its packages, and the engine's own textures. Models can also be in folders inside of `models`, such as `furniture/chair`.
- With `--kind model`, each model also has `min` and `max`, the corners of the box around it in metres, seen from its origin, and its number of `triangles`. All of them are read for that, so the first time can take a while. A [map places one](maps.md#models) with a line such as `model furniture/chair at 1 2 0`.
- `limits` says how each model compares with what the [settings](projects.md#model-budgets) allow. It has the `model_type`, the `limit` of that type, and `now`, which is the file as it is, each with `triangles`, `texture_size` and `bones`. `over` is true if any of them is too high. Then [`reduce-model`](models.md#heavy-models) makes a lighter copy, except of a model with too many bones. `before` is what Blender gave, if `import-models` made the model lighter than that.
- With `--kind sound` or `--kind music`, each also has `seconds`, how long it lasts, unless its file is broken.
- `file` and `package` say where each comes from. Without a `package`, the file is the project's own, and without a `file`, it is part of the engine.
- `used` is false if no map, group, material, model or script names it, and the game doesn't use it by itself either. A script can put a name together from parts, which is not noticed, so look into the scripts before you delete a file. A word in a script or an entity that is also the name of a file counts as a use.
- `missing` lists files that are named but not there, with the file and the line that names them first. Names in scripts are not checked.
- `mistakes` lists files that can't be read. What only they use counts as not used.
- It shows at most 1000. `count` says how many there are, and `--skip 1000` shows those after them. A folder with more than 10,000 files is an error.

## Several players

    isotope-editor play-map --folder my-game --players 3 --delay 100 --loss 2

- `--players` opens a window for each of up to 4 players. Closing the first one closes all.
- `--delay` is how many milliseconds packets take to the server and back, up to 1000. The game handles them in steps, so it can be up to a sixtieth of a second more each way.
- `--loss` is the percentage of packets that get lost each way, up to 50.
- In a running game, the command `simulate-network` of the [console](console.md#the-connection) adds more of both for one player.
- The server listens only on this computer. For players on others, use `isotope-server`.
- `--until-input-ends` closes the game when its standard input ends. Programs that start it can use that, so that the game never outlives them. It works for every command, which then ends with exit code 1.
- `join-play-map` opens the windows of the other players. `play-map` runs it by itself.

`run-game` and `screenshot` play with [several players](#test-with-several-players) without a window.

## Use a part of a map again

    isotope-editor save-group --folder my-game --map maps/start.map --revision 5f0c21d3a9b4e876 --lines '[5, 9, 10]' --group groups/table.group
    isotope-editor place-group --folder my-game --map maps/cellar.map --revision 0b94e1c27fd35a68 --group groups/table.group --at '[4, 2, 0]'

- The numbers of `lines` are those from `read-map`. They can be shapes, models, water, ladders, forces, lights, sprites, marks, player starts, paths and entities. What [follows a path](maps.md#rails-roads-and-tunnels) brings the path. A shape, model or mark brings the entity that it belongs to, but not the other shapes of that entity.
- `at` is where the middle of the lower side of the group goes. The new lines come at the end of the map.
- An entity whose name is taken gets the next free one, such as `hall-2`. The shapes, models, marks and links inside of the group follow. A link to something outside of it stays, and `compile-map` warns if it leads nowhere.
- `save-group` never replaces a file. `undo-map` takes back what `place-group` did.

## Moves

`run-game`, `screenshot` and `measure-game` take the same `--moves`, which the player does one after the other. A move either goes to a place or runs for some time:

    isotope-editor run-game --folder my-game --moves '[
        { "to": [4, 2] },
        { "to": [4, 6], "facing": 90, "jump": true },
        { "seconds": 0.5, "forward": 1 }
    ]'

- `to` is x and y in metres, as in maps. The player walks straight there, brakes, and stands at most 10 cm beside it. Then the next move begins. Where they look stays as it is, or as `facing` says.
- It finds no way around walls, and doesn't know heights. If something is in the way, the move ends after its `seconds`, which are 10 unless given. In the result of `run-game`, each place in `after` has `reached`, which is `false` then, and `position` says how far the player got.
- Without `to`, a move needs `seconds`. `forward` and `side` say how fast to run, from -1 to 1. [Players run 8 metres in a second](maps.md#sizes-that-matter-to-players), and slide about 1.6 metres when they stop.
- `jump`, `duck`, `use` and `actions` hold keys during any move.
- A move with `use` has `used` in `after`: `reached` is the entity that heard of the key, by its name, or its type if it has none. If it is `null`, `why` gives the reason: nothing to use is within 2 metres, the player looked past an entity, something is in front of it, it has `use false`, or the move before held the key too, which is no new press. Whether an entity that was reached does anything is up to its logic.
- A player can do 1000 moves, and one move can take 600 seconds. All moves of a player together can take an hour, where one without `seconds` counts as 10.
- In `run-game`, a move can also [wait for something](#test-with-several-players) with `until`, and write into the chat with `say`.
- A `start` puts the eyes of the player, which are 1.63 m above the floor when they stand. If no player has room there, or the floor is further below than a player is tall, `warnings` says where the player began instead, or where they fell to.

## Test with several players

With `players` instead of `start` and `moves`, `run-game` and `screenshot` play with up to 8 players in the same game. Each has [moves](#moves) of their own, and everyone plays at the same time. Here, `anna` stands on a plate that opens the door `vault`, and `ben` goes through it:

    isotope-editor run-game --folder my-game --players '[
        { "name": "anna", "moves": [
            { "to": [3, -4] },
            { "until": { "player": "ben", "finished": 2 }, "seconds": 20 }
        ] },
        { "name": "ben", "start": { "position": [0, 3, 1.6] }, "moves": [
            { "until": { "entity": "vault", "is": "rested" }, "seconds": 5 },
            { "to": [9, 3] }
        ] }
    ]'

A move with `until` ends as soon as what it waits for is so:

| `until` | Ends the move when |
|---|---|
| `{ "entity": "vault", "is": "moved" }` | This has happened to an entity with that name. `is` can be each `what` of the [events](#what-happened-in-a-game). It is enough if it happened before the move began. |
| `{ "entity": "vault", "is": "moved", "from_now": true }` | The same, but only if it happens after the move began |
| `{ "entity": "vault", "property": "open", "equals": true }` | A property of an entity with that name has this value: a number, `true`, `false` or a text. With `"above": 3` or `"below": 3` instead of `equals`, it is a number above or below that one. |
| `{ "at": [9, 3] }` | This player is at most half a metre from there, or as far as `within` says. A third number in `at` also counts the height of their feet. |
| `{ "entity": "cart", "at": [9, 3, 1] }` | The middle of the shapes of an entity with that name is that close to there, as in `places` |
| `{ "player": "ben", "at": [9, 3] }` | Another player is that close to there |
| `{ "player": "ben", "finished": 2 }` | Another player has finished their first two moves. With 0, they only have to be in the game. |

- That something came to rest is only known a quarter of a second later.
- It waits for 10 seconds at most, or as long as `seconds` says. Then the next move begins anyway. Meanwhile, the player stands, or does what the rest of the move says, such as `"forward": 1`, `"duck": true` or `"use": true`. It can't be in one move with `to`.
- `missed` in the result lists every move that didn't get to its place or waited in vain, with the player, the number of the move from 0, and the reason. If it is empty, everything went as planned. These are the first 50, each with a reason of up to 300 characters, and `missed_left_out` counts the rest.
- The only player of `moves` can wait in the same way, except for another player. Each place in `after` then has `happened`, and `missed` lists the moves that waited in vain.
- A property is what the [type of the entity](entity-types.md) or its [script](scripts.md) declares, also with `state`. Numbers are equal only if they are exactly the same, so use `above` and `below` for what is not a whole number.
- `players` in the result says for each one where they started and how they were `after` each move: the `seconds` since the first move of the game, the position, what the use key reached (`used`), and what they hold (`item`), what they carry (`carries`) and what they control (`controls`).
- `after` has the last 100 moves of each player, also of the only one, so that a long game does not fill the result. `after_left_out` then says how many came before them, which is the number of the first move that is listed.
- `events` have the `player` who used, touched, struck or started the entity last, also through a link, and `texts` have the `player` who got them.
- Who has done all moves stands still, without any key, until the others are done. So give a move that waits to whoever has to hold a key until the end. With `"leaves": true`, the player leaves the game instead.
- `"joins_after": 5` lets a player join 5 seconds after the first move of the others.
- `delay` and `loss` make the connection of one player bad, as in [`play-map`](#several-players). What the others do counts as soon as the server knows it, also before this player can see it.
- Players bump into each other, and only one can start at the same place. Who has no `start`, or no room there, begins at the next free player start of the map.
- The same input gives the same result each time, also where the scripts of entities use random numbers. What can still differ are random numbers from `math.random` outside of a function or in [item scripts](item-scripts.md), and scripts that reach their time limit.

### The chat, the rules and other maps

    isotope-editor run-game --folder my-game --rules '{ "round-minutes": 2, "friendly-fire": false }' --players '[
        { "name": "anna", "moves": [{ "seconds": 1, "say": "open the gate", "channel": "team" }] },
        { "name": "ben", "moves": [{ "until": { "entity": "gate", "is": "moved" }, "seconds": 5 }] }
    ]'

- `say` writes a line of up to 200 bytes into the chat when the move begins, as the player would, with the `channel` if the game has such. [A script decides who gets it](scripts.md#players-who-write-to-each-other), and `texts` in the result lists what arrived. It also works for the only player.
- `said` in `after` is `false` if the line never left, because 8 lines of this player still waited for the server. The server takes one line in a second from each player, and 5 at once from someone who has been quiet for a while. `warnings` says how many lines still waited when the game ended, so add a move that waits.
- `--rules` sets the [rules of the server](servers.md#rules), which scripts read with `server_rule`: for each name a number, `true`, `false` or a text. They are checked as on a server. Here, the only player gets them too.
- When a script asks for another map with [`change_map`](script-functions.md#change_map), the game goes on there [as on a server](servers.md#several-maps): everyone joins again at its player starts, without what they held, and the rules and what scripts keep stay. Moves go on, and the time of `events`, `texts` and `after` counts on. `maps` in the result lists each map that was asked for, with the `seconds` since the first move and the `place` that the script named. With `failed`, it says why the game stayed where it was, such as a map that is missing, which is not tried again.
- The `place` does not count, because only a game that someone plays alone puts the player there. The first 16 maps are listed, and the game changes to no more; `maps_left_out` counts what scripts asked for afterwards. `map` in the result stays the one that the game began with, and `screenshot` stays on its map.

`screenshot` takes pictures through the eyes of any `player`. These two are from the same moment, when `ben` has finished the second move:

    isotope-editor screenshot --folder my-game --output end.png --player ben --also '[
        { "after": 2, "moves_of": "ben", "player": "anna", "output": "anna.png" },
        { "after": 2, "moves_of": "ben", "player": "ben", "output": "ben.png" }
    ]' --players '[
        { "name": "anna", "moves": [{ "to": [3, -4] }, { "until": { "player": "ben", "finished": 2 } }] },
        { "name": "ben", "moves": [{ "until": { "entity": "vault", "is": "rested" } }, { "to": [9, 3] }] }
    ]'

- `after` counts the moves of `moves_of`, or else of the `player` whose eyes the picture is from. That is the first player unless given.
- `--output` is the picture when everyone has done all moves. Who left can't take it, so somebody has to stay.

## What happened in a game

`run-game` lists what entities did in `events`, each with its `seconds` since the player appeared, and the `name`, `type` and `line` of the entity:

| `what` | Meaning |
|---|---|
| `activated` | A link or a script started it |
| `pressed` | It worked as a button |
| `moved`, `rested` | It began to move by more than 1 cm, or came to rest. `offset` is how far it is then from where the map puts it, in metres. |
| `broke` | It broke |
| `removed` | Something took it out of the game, such as a script with `remove` |
| `failed` | A script failed, or took too long. `message` has the reason with the file and the line. |
| `logged` | Its script wrote the text in `message` with [`log`](script-functions.md) |
| `lit`, `dark` | Its lights went on or out, as a [`lamp`](entity-types.md#lamp) does. If they flicker, `message` has the letters that say how. Lights that are dark from the start are not listed. |
| `sounding`, `silent` | A sound of it that goes on, or that of its area, began or changed, or nothing of it goes on any more. `message` has the names of what sounds now with their volumes, such as `hum 0.5`. What sounds from the start is not listed. |

- These are the first 100 events. `event_count` says how many there were, and `events_left_out` how many of those that were asked for are not listed. An entity that is started again and again counts once until that stops for a quarter of a second.
- `--events` chooses others, so that a long game still gives a short answer:

      isotope-editor run-game --folder my-game --events '{ "of": ["vault", "lamp"], "what": ["moved", "lit", "dark"], "limit": 20, "newest": true }'

  `of` keeps the entities with these names, and all of these types. `what` keeps these kinds. `limit` is how many come back, up to 1000, and `newest` gives the last ones instead of the first. Each of them can be left out.
- `texts` lists what the server wrote on the screen of a player: `place` is `message` for a line of [`show_message`](script-functions.md#show_message), `chat` for one of [`send_text`](script-functions.md#send_text), with `from` and `channel` if it has them, and the place of [`show_text`](script-functions.md#show_text) otherwise, where a `text` of `null` means that it is empty again. Each has its `seconds` since the first move. A text is listed when it arrives or changes, and a message that comes again within a second only once. These are the first 50, and `texts_left_out` counts the rest.
- `--places-of '["vault", "cart"]'` asks where entities are at the end of the game. `places` then has for each its `position`, the middle of its shapes, its `turn` in degrees to the left, seen from above, if it is turned, and the `path` that it follows with its `distance` along it. Up to 8 entities with the same name are listed. `position` is `null` without shapes, and `missing` is `true` if nothing has the name any more.
- Of what scripts write with `log`, the first 10 lines of each entity are listed, and at most 50 of all together, so that a script that writes at every tick doesn't push out the rest. `event_count` counts all of them.
- What is created and removed in the same tick is not listed.
- `warnings` lists scripts and other files that the game left out because of a mistake, players who did not begin where their `start` said, and [lines for the chat](#the-chat-the-rules-and-other-maps) that never got to the server.
- View scripts don't run, so what they draw is not among the `texts`, and what [item scripts](item-scripts.md) write with `log` is only in the [log](#logs-and-crash-reports). [`screenshot` with the same moves](#pictures-of-a-game-that-plays) shows both.

## Where the time goes

`measure-game` takes the same `--folder`, `--map`, `--start` and `--moves` as `run-game`, and plays them in the same client and with the same server as a real game, with its scripts, but without a window or sound:

    isotope-editor measure-game --folder showcase --renderer soft --size '[320, 180]' --moves '[{ "seconds": 2, "forward": 1 }]' --json

The result, shortened and with line breaks:

```json
{
  "map": "showcase/maps/start.map",
  "renderer": "soft",
  "frames": 120,
  "seconds": 1.842277198,
  "frame": { "average": 15.352, "percentile_99": 18.119, "slowest": 21.427 },
  "times": [
    { "name": "soft", "average": 14.743, "percentile_99": 17.288, "slowest": 20.383 },
    { "name": "game_scripts", "average": 0.234, "percentile_99": 0.327, "slowest": 0.352 },
    { "name": "scene", "average": 0.039, "percentile_99": 0.068, "slowest": 0.075 }
  ],
  "counts": [
    { "name": "Draw calls", "unit": "number", "average": 27.08, "most": 34, "last": 25 },
    { "name": "Memory", "unit": "bytes", "average": 87898043.73, "most": 88350720, "last": 88350720 }
  ],
  "slowest": [
    { "at": 0.018119203, "took": 21.427, "times": { "game_scripts": 0.298, "soft": 20.383 } }
  ],
  "warnings": []
}
```

- All times are milliseconds, except `seconds` and `at`. `frame` is a whole frame, and `times` has the part of each module. `percentile_99` means that only one frame in a hundred took longer.
- `waiting` is the short time between two frames, because nothing waits for a screen here.
- `counts` are what modules counted, and `slowest` has the 10 slowest frames, with the seconds since the first one.
- Measuring starts when the player has seen the map for 10 frames, and pauses while a script opens another map. It is about the last 3600 frames, which are a minute of the game. If the game ends early, so does the report.
- Each second of the game has 60 frames, drawn as fast as the computer can. With `gl`, that can be faster than real time. With `soft`, a large picture can need 20 seconds or more, so give short moves and a smaller `--size`. It is 1280 x 720 unless given.
- With `gl`, the times are what the processor does. How long the graphics card draws isn't in them.
- The controls of the game decide what a move can do: jumping, ducking, using and the game's own actions need a key that can be held down. The turn of the wheel can't.
- The settings of the player don't count, only those that the project chose. Nothing is saved. `Memory` is all that this program uses, which is more than the game alone if an agent runs the command in the window of the editor.

### A bad connection

`measure-game` also says how good the connection between the player and the server was. With `--delay` and `--loss`, it makes that connection bad, as in [`play-map`](#several-players):

    isotope-editor measure-game --folder showcase --renderer soft --size '[320, 180]' --delay 100 --loss 5 --moves '[{ "seconds": 12, "forward": 1 }]' --json

The result then has this too, shortened:

```json
"network": {
  "delay_ms": 151.0,
  "lost_to_player_percent": 5.11,
  "lost_from_player_percent": 5.0,
  "to_player_bytes_per_second": 3459.2,
  "from_player_bytes_per_second": 11611.4,
  "corrections_per_second": 0.0,
  "farthest_correction": 0.0,
  "to_player_by_kind": [
    { "name": "this player", "bytes_per_second": 3271.2 },
    { "name": "lamps", "bytes_per_second": 74.0 }
  ]
}
```

- The values are those at the end of the moves: of the last 5 seconds of the game, and of the last 10 for lost packets. So play for more than 10 seconds to measure a loss.
- What isn't known yet is missing, such as the delay in a very short game. `network` is missing if the game was shorter than a second or ended early.
- `--delay` counts in the time of the game, so it doesn't matter how long the frames take to draw. `delay_ms` is a few frames more, because the game handles packets once in each frame. Without `--delay`, it is about 16.
- `corrections_per_second` is how often the server put the player somewhere else than their own game did, and `farthest_correction` how far, in metres.
- `to_player_by_kind` says what the traffic to the player is for: the types of entities, the player, and other packets.

## Pictures of a game that plays

`screenshot` takes the same [`--moves`](#moves) as `run-game`, or the same [`--players`](#test-with-several-players). This walks into the button of the map `machines`, and saves the opened door and then the raised lift:

    isotope-editor screenshot --map machines --output lift.png --position '[1.2, -3.8, 2.2]' --facing 40 --moves '[
        { "seconds": 1, "forward": 1, "facing": 14 },
        { "seconds": 0.5, "facing": -90 },
        { "seconds": 0.21, "forward": 1 },
        { "seconds": 0.9, "forward": 1, "facing": 0 },
        { "seconds": 7 }
    ]' --also '[
        { "after": 3, "output": "door.png", "position": [-4, -2.5, 1.8], "facing": 28 }
    ]'

- `--output` is the picture after all moves. `--also` adds up to 8 others from the same game, and `after` says how many moves come before each one. 0 is the moment when the player has appeared.
- A move with `"use": true` presses the use key. `facing` and `pitch` aim at what to use.
- A move with `"actions": ["throw"]` throws what the player carries, if the game has that action.
- A move with `"actions": ["flare"]` holds the keys of [actions that the game named itself](controls.md#in-scripts). A move without them releases the keys, so two moves in a row with the same one are one press. This also works for items with [scripts of their own](item-scripts.md), once the player holds one.
- Without a `position`, a picture shows what the player sees, also the flashes, shaking and messages of scripts, and what view scripts draw, but not the crosshair and the debug view. From a chosen place, the player is in it too.
- While a script lets the player [see from elsewhere](scripts.md#let-players-control-something), such as through a camera on a wall, a picture without a `position` is from there. It looks where the moves do, whatever `--facing` and `--pitch` say.
- `--camera follow` shows the player with one of the [cameras](projects.md#project-settings) of the game, whichever the project allows, and with the crosshair. Then `facing` and `pitch` are where the player looks.
- `--menu pause` shows the picture with that [menu](menus.md) of the project open over the game, with the players and messages of the game. Each picture of `--also` can have a `menu` of its own.
- `--size '[640, 360]'` is the width and height of every picture in pixels, from 100 to 4096. They are 1280 and 720 unless given. All pictures of a call together can have at most 4096 x 4096 pixels, so a call with `--also` needs a smaller size: nine pictures can be up to 1864 x 1864.
- `--output` makes the folders inside the project that are missing, such as `my-game/shots/today/door.png`. It never makes a folder beside the projects.
- Two pictures can't have the same name, also if only capital and small letters differ.
- [Agents](agents.md) get every picture with the answer, so they can leave out `output`, and then no file is saved. Such a picture is called `picture`, or `also[0].picture` for the first of `also`. This also works for `screenshot-menu` and `screenshot-model`. On the command line, `--output` is needed.
- The same command gives the same picture each time.
- If one picture can't be saved, none is, and no new folder stays.

### Pictures with debugging shapes

`--show` draws [debugging views](debug-shapes.md), such as what players bump into and the areas of triggers:

    isotope-editor screenshot --folder my-game --output my-game/areas.png --position '[0, -6, 3]' --show '["collision", "triggers"]'

- A name that no view has is an error that lists all of them.
- The shapes of the server need a running game. So with `--show`, the map has run for a fraction of a second before the picture, and before the first move. The player is then in a picture from a chosen `position`, as with moves.
- `hitboxes` and `skeletons` show the player, so they need a picture with the player in it.
- `scripts` and most of `sounds` show what happened a moment ago, so give some `--moves`.

## Input

- Every input is an option after the command: the input `start_map` would be `--start-map VALUE`.
- Text is taken as it is. Numbers and lists are written as JSON, such as `--position '[0, 0, 8]'`. For yes or no, `--name` alone means yes.
- `--input JSON` gives all inputs at once, and `--input -` reads that JSON from standard input. This avoids trouble with quotes. It may have up to 1 MiB.
- `--workspace FOLDER` names the folder that holds your projects. It is the current one unless given. Commands can't read projects or write files anywhere else, neither with `..` nor through a link. `--folder` takes only the name of a project's folder, never a path: for the project in `examples/last-train`, write `isotope-editor --workspace examples play-map --folder last-train`.

## Output

Without `--json`, results are readable text on standard output, and errors go to standard error.

With `--json`, standard output holds one line of JSON and nothing else: the result, or the error if the exit code is not 0. Warnings of the program itself go to standard error. The full log is in the [folder for logs](#logs-and-crash-reports). `--help` is always text; `list-commands` gives the same facts as JSON.

| Exit code | Meaning | `error` in JSON |
|---|---|---|
| 0 | Done | |
| 1 | The command failed | `failed` |
| 2 | The command or its input is wrong | `unknown_command` or `invalid_input` |
| 3 | The user must confirm first | `needs_confirmation` |
| 101 | The program crashed. The error names the [crash report](#logs-and-crash-reports). | `crashed` |

    $ isotope-editor compile-map --folder my-game --json
    {"error":"failed","message":"unknown statement \"bax\"","file":"my-game/maps/start.map","line":7,"fix":"a statement is ambient, light, sky, sun, spawn, box, wedge, cylinder, arch, sphere, hull, model, ladder, water, force, path, sweep, repeat, repeat-model or entity"}

Every error has a `message`. `file` (from the workspace), `line` and `fix` are there when they are known. `invalid_input` has `problems` instead: a list with the `field`, what was `expected` and what was `found`.

## Logs and crash reports

The editor, the game and the server write their logs and crash reports to one folder:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\Isotope\logs` |
| macOS | `~/Library/Application Support/Isotope/logs` |
| Linux | `~/.config/isotope/logs`, or `isotope/logs` in `$XDG_CONFIG_HOME` if that is set |

An [exported game](export.md) has its own folder `logs`, in its folder under `games` beside this one.

A crash report holds:

- The program, its version, the system, the kind of processor and, in the game, the graphics card.
- What failed, and the name of the thread.
- The calls that led there, with the names of functions and files but without folders. After a mistake in our own Rust code, it also has the folders on the computer that built the program.
- The last 200 messages of the log, which can have names of maps, players and folders in them.

It has nothing else from the memory of the program. To report crashes outside of our code too, such as in the driver of the graphics card, each program starts itself once more, as a small process with `--watch-for-crashes` that only waits for the program to end. A normal end leaves no report, and neither does ending the program from outside.

After a crash, the window of the editor says so once, the next time it opens, and can open the folder. `isotope-editor show-crash-reports` and **Help**, **Show crash reports** lead there too. Isotope never sends a report to anyone.

To use another folder, name it in `ISOTOPE_LOG_FOLDER`. This also works for exported games:

    ISOTOPE_LOG_FOLDER=my-logs isotope-server

If the system names no folder for your files, the programs use `logs` in the current folder. They refuse if that is a link, because the current folder can be a project from a stranger, and the link could lead anywhere.

`ISOTOPE_LOG=debug` shows more in the console. The files have those messages anyway.

## Licenses

Each program contains the license texts of the libraries, fonts and other parts in it, and prints them:

    isotope-editor show-licenses
    isotope-game --licenses
    isotope-server --licenses

They are in `licenses.txt` in the folder of each program's crate. A test finds the libraries for Windows, Linux and macOS, and collects their texts. It fails when a file is out of date, or when a library has a license that doesn't fit ours. After a change to the libraries, run this and commit the files:

    UPDATE_DOCS=1 cargo test -p modules --test licenses -- --include-ignored

If `licenses.txt` has a conflict after a merge, solve those in `Cargo.toml` and `Cargo.lock` first. Then run the same command, which writes the file anew, and don't edit it by hand.

It may download libraries that only other systems need. What isn't a library, such as a font, belongs in the list `OTHERS` in `crates/modules/tests/licenses.rs`.

## Safety

- Only `edit-map`, `change-things`, `place-group`, `write-file`, `write-files`, `edit-file`, `rename-file`, `delete-file` and the commands that undo and redo replace or delete a file that you wrote, and they keep the old version. `copy-from-project` with `--replace` replaces files and keeps nothing, and `delete-file` keeps nothing of a picture or a model. `install-package` and `remove-package` change the packages of a project, and only the table `packages` in its settings. `import-models` replaces only models that it made itself, from Blender files that it never changes. For all others: if a file exists, choose another name or delete it yourself.
- A command that can't be undone, or that may break something, needs `--confirm`. So far, these are `delete-file`, and `remove-package` if something still uses the package. Coding agents: add it only after the user agreed to that very call. For agents that connect through MCP, the program [asks the user itself](agents.md#allow-or-refuse-a-command).

## Add a command

Write a function and describe its input and result, as the documentation of `crates/commands` shows. Then register it in `registry.slot::<commands::Commands>()` from a module, or in `crates/isotope_editor/src/lib.rs` if it belongs to the editor. It appears on the command line by itself. If what it does can't be undone, make it with `Command::needs_confirmation`. Its description is what people read before they allow it, so say what is lost. An input can't be called `workspace`, `input`, `json`, `confirm` or `help`.

Afterwards, `UPDATE_DOCS=1 cargo test -p isotope_editor --test references` writes the [command reference](command-reference.md).
