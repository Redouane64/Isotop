# Command reference

All commands of `isotope-editor`, with what goes in and what comes out. [Command line](commands.md) explains how to use them. This page is made from the code: `UPDATE_DOCS=1 cargo test -p isotope_editor --test references` writes it.

## build-package

Packs a project into one new file, to share it. Refuses a project that has no author, license or engine version, or files that would not work.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `output` | text | required | The new file, such as city-props.package. Never replaces one. |

| Result | Value | Description |
| --- | --- | --- |
| `output` | text | The new file. |
| `bytes` | a whole number of at least 0 | Its size. |
| `files` | a list (each: an object) | What is in it, sorted by name. |
| `files[].name` | text | Its path in the project. |
| `files[].bytes` | a whole number of at least 0 | Its size. |
| `left_out` | a list (each: text) | Files in the folders of the project that are not in the package, because the engine does not read them. |

## change-things

Changes things of a map by the names of their entities, without calculating lines or corners: sets values and materials, moves, turns, resizes, copies, deletes, hollows and cuts, makes entities of shapes, links them, bends paths, lays rails and roads along them, puts trains on them, and adds new things. Makes all steps in their order as one change, or none. only_try shows what would happen. undo-map takes it back. Example of steps: [{"names": ["hall"], "grow": [0.5, 0, 0]}, {"names": ["hall"], "side": "-y", "set": {"texture": "crate"}}, {"names": ["bell"], "link": {"to": "hall"}}]

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text | required | The map, such as maps/start.map. |
| `revision` | text or null | `null` | The version that line numbers are from. Needed only if a step has lines. Refused if the map has changed since. |
| `steps` | a list from 1 to 100 items (each: an object) | required | What to do, in this order. Each step chooses things with one of names, paths, lines or new, and does one thing with them. Only add chooses nothing. |
| `steps[].names` | a list (each: text) or null | `null` | Chooses all entities with these names, and their shapes, models, marks and lights. |
| `steps[].paths` | a list (each: text) or null | `null` | Chooses the paths with these names. |
| `steps[].lines` | a list (each: a whole number of at least 0) or null | `null` | Chooses things by their lines in that revision, whatever earlier steps did. |
| `steps[].new` | a whole number of at least 0 or null | `null` | Chooses what an earlier step made or changed. The first step is 0. Of copy, only the copies. |
| `steps[].parts` | "shapes" or "both" or "entity" or null | optional | Which part of chosen entities. Usually not needed: set finds the part that has the value, hollow, cut, side, make_entity, add_to and release take shapes, and all else takes both. |
| `steps[].set` | an object (each value: text or a number or true or false or a list (each: a number) or null) or null | optional | Gives values by name, as maps write them, such as {"speed": 3, "texture": "crate"}. null takes one out. A new name of an entity also changes its shapes, marks, lights and links to it, and a new path of a path, which is its name, what follows it. |
| `steps[].side` | text or null | `null` | Only with set: the side that gets its own texture, tile or shift, such as +x, -z or slope. |
| `steps[].move` | a list of 3 items (each: a number) or null | `null` | Moves by this many metres along x, y and z. |
| `steps[].rotate` | an object or null | optional | Turns. |
| `steps[].rotate.axis` | "x" or "y" or "z" or a list of 3 items (each: a number) | required | x, y or z, or a direction as three numbers. z turns on the floor. |
| `steps[].rotate.degrees` | a number | required | Counter-clockwise, seen from where the axis points to. From above for z. |
| `steps[].scale` | a number or a list of 3 items (each: a number) or null | optional | Makes this many times as large: one number, or one for each axis. Models take only one number. |
| `steps[].resize` | a list of 3 items (each: a number or null) or null | `null` | Gives a new size in metres on x, y and z. null keeps it. |
| `steps[].grow` | a list of 3 items (each: a number) or null | `null` | Adds this many metres to the size on x, y and z. Negative numbers make it smaller. |
| `steps[].keep` | a list (each: "-x" or "+x" or "-y" or "+y" or "-z" or "+z") or null | optional | Only with resize and grow: the sides that stay where they are, such as ["-x", "-z"]. The middle stays on the other axes. |
| `steps[].around` | a list of 3 items (each: a number) or null | `null` | Only with rotate and scale: the point that stays where it is. Unless given, the middle, or the origin of a single model. |
| `steps[].axes` | "world" or "own" or null | optional | Only with move, rotate, scale, resize and grow: world unless given. own are those of a single shape or model that is turned. |
| `steps[].copy` | an object or null | optional | Puts copies further away. Their entities get free names, such as hall-2. |
| `steps[].copy.by` | a list of 3 items (each: a number) | required | How far each is from the one before, in metres. |
| `steps[].copy.count` | a whole number from 1 to 100 | `1` | How many. |
| `steps[].points` | a list from 1 to 100 items (each: an object) or null | optional | Only for paths: changes their points, in this order. |
| `steps[].points[].move` | an object | required | Puts a point elsewhere. |
| `steps[].points[].move.point` | a whole number of at least 0 | required | Its number. The first point is 1. |
| `steps[].points[].move.to` | a list of 3 items (each: a number) | required | Its new place, in metres. |
| `steps[].points[].radius` | an object | required | Of the bend at a point. |
| `steps[].points[].radius.point` | a whole number of at least 0 | required | Its number. The first point is 1. |
| `steps[].points[].radius.radius` | a number or null | `null` | In metres. As large as fits unless given. |
| `steps[].points[].add` | an object | required | Adds a point. |
| `steps[].points[].add.at` | a list of 3 items (each: a number) | required | Its place, in metres. |
| `steps[].points[].add.after` | a whole number of at least 0 or null | `null` | The point that it comes after. 0 is the start, and the last one counts unless given. |
| `steps[].points[].remove` | an object | required | Removes a point. A path keeps at least 2, or 3 if it is closed. |
| `steps[].points[].remove.point` | a whole number of at least 0 | required | Its number. The first point is 1. |
| `steps[].lay` | an object or null | optional | Only for paths: adds a ready set of lines that follow them, such as rails with sleepers. Where a path is the same as another one that has the same lines already, as at a switch, it gets none, so nothing lies there twice. |
| `steps[].lay.set` | text | required | rails, road, tunnel, or a group of the project with one path and what follows it, such as groups/fence.group. |
| `steps[].lay.width` | a number from 0.01 to 100.0 or null | `null` | From the left to the right side, in metres. That of the set unless given. |
| `steps[].lay.materials` | an object (each value: text) | `{}` | Other materials for those of the set, such as {"metal": "steel"}. rails have metal and planks, a road concrete and tiles, and a tunnel concrete and bricks. |
| `steps[].lay.height` | a number from -100.0 to 100.0 | `0.0` | How far above the path the set lies, in metres. Below it if negative. 0 is for a path on the ground. rails are 0.2 high, so -0.2 is for a path along their tops. |
| `steps[].put_on` | an object or null | optional | Puts trains and their shapes on a path, turned along it, and stops at the nearest place on it. For shapes that are no entity yet, use make_entity before. |
| `steps[].put_on.path` | text | required | The name of the path. The entity gets it too. Its shapes go to the nearest place on it. |
| `steps[].put_on.height` | a number or null | `null` | How far their lower side is above the path, in metres. Unless given, they stand on what lies along it, such as rails. |
| `steps[].delete` | true or false | `false` | true removes the things, and with a path what follows it. |
| `steps[].hollow` | a number of at least 0.01 or null | `null` | Makes rooms of boxes, with walls this thick in metres. |
| `steps[].cut` | an object or null | optional | Cuts shapes in two. |
| `steps[].cut.axis` | "x" or "y" or "z" or a list of 3 items (each: a number) | required | The way across the cut: x, y or z, or a direction as three numbers. z cuts level. |
| `steps[].cut.through` | a list of 3 items (each: a number) or null | `null` | A point that it goes through. The middle of each shape unless given. |
| `steps[].cut.keep` | "both" or "back" or "front" or null | optional | Which parts stay. Both unless given. |
| `steps[].make_entity` | an object or null | optional | Makes a new entity of the shapes, such as a door. |
| `steps[].make_entity.type` | text | required | Its type, as list-entity-types names it. |
| `steps[].make_entity.name` | text or null | `null` | Its name. A free one unless given, such as door-1. |
| `steps[].make_entity.values` | an object (each value: text or a number or true or false or a list (each: a number)) | optional | Its values, as for set. |
| `steps[].add_to` | text or null | `null` | Gives the shapes to the entity with this name. Lights too, which it then switches. |
| `steps[].release` | true or false | `false` | true gives the shapes back to the world. An entity that needs shapes and has none left goes. |
| `steps[].link` | an object or null | optional | Lets the entity activate another one, besides those that it has. |
| `steps[].link.to` | text | required | The name of the entity that gets activated. |
| `steps[].link.property` | text or null | `null` | The property that holds the link. Needed only if the type has several. |
| `steps[].add` | a list from 1 to 1000 items (each: text or an object) or null | optional | Adds new things at the end of the map. |
| `steps[].add[].kind` | text | required | What it is: entity, light, spawn, box or another statement of maps. |
| `steps[].add[].type` | text or null | `null` | Only for an entity: its type, as list-entity-types names it. |
| `steps[].add[].values` | an object (each value: text or a number or true or false or a list (each: a number)) | optional | Its values by name, as for set, such as {"at": [0, 0, 2.8], "radius": 8}. The name of an entity is one too. |
| `only_try` | true or false | `false` | Changes nothing, and only says what the steps would do. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |
| `written` | true or false | Whether the map was changed. Not if only_try was given. |
| `warnings` | a list (each: an object) | Problems with entities and textures that the map did not have before, with their new lines. Only the first 20 of the entities are compared. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |
| `solved` | a list (each: an object) | Problems that it had before and no longer has, with their old lines. |
| `solved[].file` | text | The map, a script, or another file such as a material. |
| `solved[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `solved[].message` | text | What is wrong. |
| `solved[].fix` | text or null | What to do about it, if that is known. |
| `steps` | a list (each: a list (each: a whole number of at least 0)) | For each step, the lines that its things have now. Without those that it deleted. |
| `lines` | a list (each: an object) | What the changed and new lines say now. The first 100. |
| `lines[].line` | a whole number of at least 0 | Its number. The first line of the file is 1. |
| `lines[].text` | text | What it says. |
| `gone` | a list (each: an object) | The lines that are gone, with the numbers that they had. The first 100. |
| `gone[].line` | a whole number of at least 0 | Its number. The first line of the file is 1. |
| `gone[].text` | text | What it says. |

## check-project

Checks a project's settings and folders, and that its start map exists. Warns about files that can't be read, scripts with mistakes or wrong names, names that differ from the file in upper and lower case, Blender files whose models are missing or old, and characters in the texts of menus, translations and scripts that no font has.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |

| Result | Value | Description |
| --- | --- | --- |
| `name` | text | Name of the game. |
| `version` | text | Version of the game. |
| `author` | text | Who makes it. |
| `license` | text | What others may do with it. |
| `start_map` | text | The map that opens first. |
| `warnings` | a list (each: an object) | Mistakes that don't stop the project from opening. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## compile-map

Compiles a map with its light, as the game does when it opens one, and says what is in it. Writes no file to the project, but keeps the light on this computer, so that the game opens the map faster.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. The engine's own maps unless given. |
| `map` | text or null | `null` | The map, such as maps/start.map. The one that opens first unless given. |
| `quality` | "preview" or "full" | `"full"` | How to calculate the light: full, as the game shows it, or preview, which is coarse and much faster. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map that was compiled. |
| `shapes` | a whole number of at least 0 | Boxes and wedges. |
| `models` | a whole number of at least 0 | Models that it places. Those with a missing or broken file count too. |
| `many` | a list (each: an object) | The lines that make several shapes or models, those that make the most first. At most 20. |
| `many[].line` | a whole number of at least 0 | The line. |
| `many[].shapes` | a whole number of at least 0 | How many shapes it makes. |
| `many[].models` | a whole number of at least 0 | How many models it places. |
| `lights` | a whole number of at least 0 | Lights. |
| `spawns` | a whole number of at least 0 | Places where players appear. |
| `entities` | a whole number of at least 0 | Entities that this program knows. |
| `triangles` | a whole number of at least 0 | Triangles that can be seen. |
| `lightmaps` | a whole number of at least 0 | Pictures that hold the light. |
| `seconds` | a number | How long it took, mostly for the light. Much less if this computer has kept the light from before. |
| `areas` | a whole number of at least 0 | Areas that the map was split into, along its walls. From each of them, the game only draws those that may be visible. |
| `warnings` | a list (each: an object) | Parts of the map that don't work, though the rest does. At most 20 about entities, about shapes that flicker, and about wrong names in scripts. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## copy-file

Copies a map, a group or a file that list-files lists to a new file in the same folder. Never replaces a file.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `file` | text | required | The file, such as maps/start.map, groups/table.group or menus/main.toml. |
| `to` | text | required | The new file in the same folder, such as maps/cellar.map. There must be none yet. |

| Result | Value | Description |
| --- | --- | --- |
| `file` | text | The new file. |
| `revision` | text | Names its version, for the next change. |
| `warnings` | a list (each: an object) | What doesn't work with the new file, such as a script that defines the same as the old one. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## copy-from-project

Copies files, or folders with all that is in them, from another project beside this one into this project, under the same names: such as a menu and its scripts. Either copies all or nothing. Replaces a file only with replace, and then nothing brings the old one back. Follows no links, and leaves out logs, names that start with a dot, and the key, bans and settings of a server. At most 2000 files and 256 MiB.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the folder of the project that gets the files. |
| `from` | text | required | Name of the folder of the project that has them. It stays as it is. |
| `files` | a list from 1 to 100 items (each: text) | required | The files and folders in that project, such as menus/chat.toml or view-scripts. Not isotope.toml, logs, links, names that start with a dot, or server.key, bans.toml and server.toml. In a folder, those are left out. |
| `replace` | true or false | `false` | Whether to replace files that this project has already. Otherwise they stop the copy. |

| Result | Value | Description |
| --- | --- | --- |
| `files` | a list (each: an object) | The files that this project has now, sorted by name. |
| `files[].file` | text | The file. |
| `files[].replaced` | true or false | Whether it took the place of one that was there. |
| `warnings` | a list (each: an object) | First what was left out of the folders and why, such as a link. Then what does not work with the files yet, such as names of files that were not copied. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## copy-project

Makes a new project with all files of another one beside it, without its logs, its versions for undo, its links, and the key, bans and settings of a server. Never changes an existing folder. At most 2000 files and 256 MiB.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the new folder. |
| `from` | text | required | Name of the folder of the project to copy. It stays as it is. |
| `name` | text or null | `null` | Name of the new game. That of the other one unless given. |

| Result | Value | Description |
| --- | --- | --- |
| `files` | a list (each: text) | The files in the new folder, sorted by name. |
| `warnings` | a list (each: an object) | What was left out and why, such as a link or the key of a server. Not the logs and the names that start with a dot. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## create-map

Adds a new map to a project. Refuses one with mistakes, and never replaces a file.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text | required | The new map, such as maps/cellar.map. |
| `lines` | a list of at least 1 items (each: text) | required | Its lines. The first is: isotope-map 1. A map needs at least one spawn above a floor. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |

## create-project

Creates a project with a map to walk around in. Never changes an existing folder.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the new folder. |
| `author` | text | required | Who makes the game, as players will see it. |
| `name` | text or null | `null` | Name of the game. The name of the folder unless given. |
| `license` | text | `"All rights reserved"` | What others may do with the project, such as MIT or CC-BY-4.0. Unless given, others may not reuse it. |

| Result | Value | Description |
| --- | --- | --- |
| `files` | a list (each: text) | The files in the new folder. |
| `license` | text | The license that the project now has. |

## delete-file

Deletes a map, a group or a file that list-files lists, but not the map that opens first. What still names it stops working. undo-file, or undo-map for a map, brings it back as long as the folder .isotope of the project is kept. Also deletes a PNG file of the project, such as a picture that screenshot made, and a model that import-models made. Nothing brings these back.

Needs confirmation.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `file` | text | required | The file, such as menus/main.toml, maps/cellar.map or groups/table.group. |
| `revision` | text or null | `null` | The version to delete, as read-file, read-map or the last change gave it. Refused if the file has changed since. A picture or a model has none. |

| Result | Value | Description |
| --- | --- | --- |
| `file` | text | The file that is gone. |
| `warnings` | a list (each: an object) | What worked in other files until now. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## edit-file

Changes lines of a file that list-files lists: adds, replaces or removes them. Makes all the edits or, if the game could not read the file then, none. undo-file takes them back.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `file` | text | required | The file, such as menus/main.toml. |
| `revision` | text | required | The version that the line numbers are from, as read-file or the last change gave it. Refused if the file has changed since. |
| `edits` | a list from 1 to 1000 items (each: an object) | required | What to change. All line numbers are those of that version, whatever the other edits add or remove. |
| `edits[].line` | a whole number of at least 1 | required | The first line to change. New lines come before it if none is removed. One more than the map has lines adds to its end. |
| `edits[].remove` | a whole number of at least 0 | `0` | How many lines to remove, starting there. |
| `edits[].insert` | a list (each: text) | `[]` | The lines to put there. |

| Result | Value | Description |
| --- | --- | --- |
| `file` | text | The file. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |
| `warnings` | a list (each: an object) | Parts that don't work yet, such as names of files that are still missing: all in this file, and what the change broke in others. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## edit-map

Changes lines of a map: adds, replaces or removes them. Use it to write text yourself, such as many new shapes or comments, and change-things to change what is there by name or by a size. Makes all the edits or, if the map would have a mistake, none. Says which problems of the entities and textures are new or solved. only_try changes nothing and shows what would happen. undo-map takes the edits back. compile-map finds the other problems, and screenshot shows the map.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text | required | The map, such as maps/start.map. |
| `revision` | text | required | The version that the line numbers are from, as read-map or the last change gave it. Refused if the map has changed since. |
| `edits` | a list from 1 to 1000 items (each: an object) | required | What to change. All line numbers are those of that version, whatever the other edits add or remove. |
| `edits[].line` | a whole number of at least 1 | required | The first line to change. New lines come before it if none is removed. One more than the map has lines adds to its end. |
| `edits[].remove` | a whole number of at least 0 | `0` | How many lines to remove, starting there. |
| `edits[].insert` | a list (each: text) | `[]` | The lines to put there. |
| `only_try` | true or false | `false` | Changes nothing, and only says what the edits would do. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |
| `written` | true or false | Whether the map was changed. Not if only_try was given. |
| `warnings` | a list (each: an object) | Problems with entities and textures that the map did not have before, with their new lines. Only the first 20 of the entities are compared. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |
| `solved` | a list (each: an object) | Problems that it had before and no longer has, with their old lines. |
| `solved[].file` | text | The map, a script, or another file such as a material. |
| `solved[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `solved[].message` | text | What is wrong. |
| `solved[].fix` | text or null | What to do about it, if that is known. |
| `inserted` | a list (each: an object) | Where the new lines are. Edits that only remove lines are left out. |
| `inserted[].edit` | a whole number of at least 0 | Which of the edits. The first is 0. |
| `inserted[].first` | a whole number of at least 0 | The number of its first new line. |
| `inserted[].last` | a whole number of at least 0 | The number of its last new line. |
| `preview` | an object or null | What would change. Only there with only_try. |
| `preview.line_count` | a whole number of at least 0 | How many lines the map would have. |
| `preview.removed` | a list (each: an object) | The lines that would go, with their present numbers. At most 1000. |
| `preview.removed[].line` | a whole number of at least 0 | Its number. The first line of the file is 1. |
| `preview.removed[].text` | text | What it says. |
| `preview.inserted` | a list (each: an object) | The lines that would be new, with the numbers that they would have. At most 1000. |
| `preview.inserted[].line` | a whole number of at least 0 | Its number. The first line of the file is 1. |
| `preview.inserted[].text` | text | What it says. |

## export-game

Makes a program of a project for Windows, Linux or macOS, which people can play without Isotope. Compiles nothing: it needs the ready-made isotope-game for that system. Can take minutes, because it calculates the light of all maps.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `output` | text | required | The new folder for the program, such as my-game-linux. Never replaces one. |
| `system` | "windows" or "linux" or "macos" or null | `null` | Where the game will run. On this computer's system unless given. |
| `server` | true or false | `false` | Makes the dedicated server instead of the game. |
| `programs` | text or null | `null` | A folder with ready-made programs, whatever their files are called. The one with this editor unless given. |

| Result | Value | Description |
| --- | --- | --- |
| `output` | text | The new folder. |
| `system` | "windows" or "linux" or "macos" | The system that the program is for. |
| `files` | a list (each: an object) | What is in the new folder. |
| `files[].name` | text | Its path in the project. |
| `files[].bytes` | a whole number of at least 0 | Its size. |
| `content` | a list (each: an object) | What the program holds of the project, sorted by name. The files in `derived` are the finished light of the maps. |
| `content[].name` | text | Its path in the project. |
| `content[].bytes` | a whole number of at least 0 | Its size. |
| `left_out` | a list (each: text) | Files in the folders of the project that are not in the program, because the engine does not read them. |
| `warnings` | a list (each: an object) | What to do before giving the program to others. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## find-in-map

Says what is where in a map, with exact numbers. Give one of three: at, a point, for what is there, the floor below, the room around it and whether a player can stand there, before you put something there; from with toward or direction, for what a straight line meets, such as whether a lamp can be seen or how thick a wall is; or box, for what is in a space. Shapes of entities count where the map puts them. Use list-things for the values of what it finds, or to find things by kind, name or material.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. The engine's own maps unless given. |
| `map` | text or null | `null` | The map, such as maps/start.map. The one that opens first unless given. |
| `at` | a list of 3 items (each: a number) or null | `null` | A point: x, y and z in metres. To put something on a floor, give a point above it. |
| `from` | a list of 3 items (each: a number) or null | `null` | Where a line starts. It needs toward or direction. |
| `toward` | a list of 3 items (each: a number) or null | `null` | The point where the line ends. |
| `direction` | a list of 3 items (each: a number) or null | `null` | The way that the line goes, through the whole map, such as 0 0 -1 for down. Its length doesn't matter. |
| `box` | a list of 2 items (each: a list of 3 items (each: a number)) or null | `null` | Two opposite corners of an upright box. What only touches it doesn't count. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names this version of the map, for the command that changes it. |
| `contains` | a list (each: an object) | What the point is in. Nothing is in a surface. |
| `contains[].line` | a whole number of at least 0 | Its line in the map. |
| `contains[].kind` | text | The first word of the line. |
| `contains[].type` | text or null | The type of an entity, such as door. |
| `contains[].name` | text or null | The name of an entity. |
| `contains[].entity` | an object or null | The entity that the shape, model, mark, light or force belongs to. All but lights move with it, and are here where the map puts them. Lights are only switched by it, and so are water and forces with `switch` alone. |
| `contains[].entity.type` | text | Its type, such as door. |
| `contains[].entity.name` | text or null | Its name. |
| `contains[].entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `below` | an object or null | The nearest solid thing below. Left out if there is none, or if the point is in something solid. |
| `below.line` | a whole number of at least 0 | Its line in the map. |
| `below.kind` | text | The first word of the line. |
| `below.type` | text or null | The type of an entity, such as door. |
| `below.name` | text or null | The name of an entity. |
| `below.entity` | an object or null | The entity that the shape, model, mark, light or force belongs to. All but lights move with it, and are here where the map puts them. Lights are only switched by it, and so are water and forces with `switch` alone. |
| `below.entity.type` | text | Its type, such as door. |
| `below.entity.name` | text or null | Its name. |
| `below.entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `below.point` | a list of 3 items (each: a number) | Where the line gets into it. |
| `below.distance` | a number | How far that is from the start, in metres. |
| `below.until` | a number | Where the line leaves it, as a distance from the start. |
| `below.side` | text or null | The side of the thing there, such as +x, as before it was turned. |
| `below.material` | text or null | The material there. |
| `below.is_solid` | true or false | Whether it stops players. Water, ladders, forces, the areas of entities and models with solid none don't. |
| `below.is_unseen` | true or false | Whether it is a shape that the map calls `unseen`: it stops players, but is not drawn. |
| `above` | an object or null | The nearest solid thing above. |
| `above.line` | a whole number of at least 0 | Its line in the map. |
| `above.kind` | text | The first word of the line. |
| `above.type` | text or null | The type of an entity, such as door. |
| `above.name` | text or null | The name of an entity. |
| `above.entity` | an object or null | The entity that the shape, model, mark, light or force belongs to. All but lights move with it, and are here where the map puts them. Lights are only switched by it, and so are water and forces with `switch` alone. |
| `above.entity.type` | text | Its type, such as door. |
| `above.entity.name` | text or null | Its name. |
| `above.entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `above.point` | a list of 3 items (each: a number) | Where the line gets into it. |
| `above.distance` | a number | How far that is from the start, in metres. |
| `above.until` | a number | Where the line leaves it, as a distance from the start. |
| `above.side` | text or null | The side of the thing there, such as +x, as before it was turned. |
| `above.material` | text or null | The material there. |
| `above.is_solid` | true or false | Whether it stops players. Water, ladders, forces, the areas of entities and models with solid none don't. |
| `above.is_unseen` | true or false | Whether it is a shape that the map calls `unseen`: it stops players, but is not drawn. |
| `room` | an object or null | How far one can go from here until something solid. Left out if the point is in something solid. |
| `room.+x` | a number or null | East. |
| `room.-x` | a number or null | West. |
| `room.+y` | a number or null | North. |
| `room.-y` | a number or null | South. |
| `room.+z` | a number or null | Up. |
| `room.-z` | a number or null | Down. |
| `standing` | "fits" or "blocked" or "no-floor" | Whether a standing player has room with the feet here, as at a spawn. |
| `nearest` | a list (each: an object) | The 10 nearest things that the point is not in, the nearest first. Things without a place, such as the sky, don't count. |
| `nearest[].line` | a whole number of at least 0 | Its line in the map. |
| `nearest[].kind` | text | The first word of the line. |
| `nearest[].type` | text or null | The type of an entity, such as door. |
| `nearest[].name` | text or null | The name of an entity. |
| `nearest[].entity` | an object or null | The entity that the shape, model, mark, light or force belongs to. All but lights move with it, and are here where the map puts them. Lights are only switched by it, and so are water and forces with `switch` alone. |
| `nearest[].entity.type` | text | Its type, such as door. |
| `nearest[].entity.name` | text or null | Its name. |
| `nearest[].entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `nearest[].distance` | a number | How far its nearest point is, in metres. |
| `hits` | a list (each: an object) or null | For from: what the line meets, in this order. It goes on behind solid things. What it starts in is left out. |
| `hits[].line` | a whole number of at least 0 | Its line in the map. |
| `hits[].kind` | text | The first word of the line. |
| `hits[].type` | text or null | The type of an entity, such as door. |
| `hits[].name` | text or null | The name of an entity. |
| `hits[].entity` | an object or null | The entity that the shape, model, mark, light or force belongs to. All but lights move with it, and are here where the map puts them. Lights are only switched by it, and so are water and forces with `switch` alone. |
| `hits[].entity.type` | text | Its type, such as door. |
| `hits[].entity.name` | text or null | Its name. |
| `hits[].entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `hits[].point` | a list of 3 items (each: a number) | Where the line gets into it. |
| `hits[].distance` | a number | How far that is from the start, in metres. |
| `hits[].until` | a number | Where the line leaves it, as a distance from the start. |
| `hits[].side` | text or null | The side of the thing there, such as +x, as before it was turned. |
| `hits[].material` | text or null | The material there. |
| `hits[].is_solid` | true or false | Whether it stops players. Water, ladders, forces, the areas of entities and models with solid none don't. |
| `hits[].is_unseen` | true or false | Whether it is a shape that the map calls `unseen`: it stops players, but is not drawn. |
| `things` | a list (each: an object) or null | For box: what is at least partly in it, in the order of the lines. |
| `things[].line` | a whole number of at least 0 | Its line in the map. |
| `things[].kind` | text | The first word of the line. |
| `things[].type` | text or null | The type of an entity, such as door. |
| `things[].name` | text or null | The name of an entity. |
| `things[].entity` | an object or null | The entity that the shape, model, mark, light or force belongs to. All but lights move with it, and are here where the map puts them. Lights are only switched by it, and so are water and forces with `switch` alone. |
| `things[].entity.type` | text | Its type, such as door. |
| `things[].entity.name` | text or null | Its name. |
| `things[].entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `left_out` | a whole number of at least 0 or null | How many more things there are, because only 200 are listed. |

## find-package-versions

Asks a Git repository which versions of a package it has.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `package` | text | required | The address of a Git repository, as install-package takes it. |

| Result | Value | Description |
| --- | --- | --- |
| `versions` | a list (each: text) | The newest first. |

## import-models

Makes the models of a project from its Blender files that are new or changed, with the Blender on this computer: models/guard.glb from models/guard.blend. The new file fits the limits of its type. Never changes a .blend file, or a .glb file that was made in another way. Without model, it skips a file that changed in the last 5 seconds, because someone may still be writing it. Can take minutes.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `model` | text or null | `null` | The only file to import, such as models/guard.blend, also if it has just changed. All in the folder models unless given. |

| Result | Value | Description |
| --- | --- | --- |
| `models` | a list (each: an object) | What happened to each file, sorted by name. |
| `models[].model` | text | The file in the project, such as models/guard.blend. |
| `models[].state` | "imported" or "up_to_date" or "exported_by_hand" or "failed" or "not_started" or "skipped" | Whether there is a new model now. |
| `models[].problem` | an object or null | Why there is no new model, unless the present one is up to date. |
| `models[].problem.message` | text | What is wrong. |
| `models[].problem.fix` | text or null | What to do about it, if that is known. |
| `models[].made` | an object or null | The new model. |
| `models[].made.output` | text | The new file in the project. |
| `models[].made.warnings` | a list (each: text) | What is not in the model or looks different, and what to do about it. |
| `models[].made.model_type` | "small_prop" or "character" or "held_item" or "large_object" | What the model is for, as the project's settings say, or else small_prop. |
| `models[].made.limit` | an object | The most that a model of this type may have. |
| `models[].made.limit.triangles` | a whole number from 0 to 4294967295 | How many triangles. |
| `models[].made.limit.texture_size` | a whole number from 0 to 4294967295 | Width and height of the largest texture, in pixels. |
| `models[].made.limit.bones` | a whole number from 0 to 4294967295 | How many bones. |
| `models[].made.before` | an object | As Blender made it. |
| `models[].made.before.triangles` | a whole number of at least 0 | How many triangles. |
| `models[].made.before.points` | a whole number of at least 0 | Points of all triangles. One counts several times where its material, its normal or its place on the texture changes. |
| `models[].made.before.textures` | a list (each: a list of 2 items (each: a whole number from 0 to 4294967295)) | Width and height of each texture, in pixels. |
| `models[].made.before.bones` | a whole number of at least 0 | How many bones. They are never removed. |
| `models[].made.before.animations` | a whole number of at least 0 | How many animations. |
| `models[].made.before.bytes` | a whole number of at least 0 | Size of the file. |
| `models[].made.after` | an object | The new file. |
| `models[].made.after.triangles` | a whole number of at least 0 | How many triangles. |
| `models[].made.after.points` | a whole number of at least 0 | Points of all triangles. One counts several times where its material, its normal or its place on the texture changes. |
| `models[].made.after.textures` | a list (each: a list of 2 items (each: a whole number from 0 to 4294967295)) | Width and height of each texture, in pixels. |
| `models[].made.after.bones` | a whole number of at least 0 | How many bones. They are never removed. |
| `models[].made.after.animations` | a whole number of at least 0 | How many animations. |
| `models[].made.after.bytes` | a whole number of at least 0 | Size of the file. |
| `models[].made.animations` | a list (each: an object) | Its animations. |
| `models[].made.animations[].name` | text | What its author called it. |
| `models[].made.animations[].seconds` | a number | How long it takes. |
| `models[].made.attachments` | a list (each: text) | The points where something can be attached. |

## inspect-package

Says what a package is, what it needs, which files are in it, and what is wrong with them, without unpacking it.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `package` | text | required | The file, such as city-props.package. |

| Result | Value | Description |
| --- | --- | --- |
| `name` | text | What its author calls it. |
| `version` | text | Its version. |
| `author` | text | Who made it. |
| `license` | text | What others may do with it. |
| `engine` | text | The oldest version of Isotope that can use it. |
| `needs` | a list (each: an object) | The packages that it needs. |
| `needs[].name` | text | Its name. |
| `needs[].version` | text | The exact version. |
| `files` | a list (each: an object) | What is in it, sorted by name. |
| `files[].name` | text | Its path in the project. |
| `files[].bytes` | a whole number of at least 0 | Its size. |
| `problems` | a list (each: an object) | What would not work in this version of Isotope. |
| `problems[].file` | text | The map, a script, or another file such as a material. |
| `problems[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `problems[].message` | text | What is wrong. |
| `problems[].fix` | text or null | What to do about it, if that is known. |

## install-package

Copies a package into a project, which can then use its files as its own. It comes from a file or from a Git repository. Another version replaces the old one. Refuses packages that would not work there. The user must confirm it if the package needs others that are not there, which are then installed too.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `package` | text | required | The file, such as city-props.package, or the address of a Git repository, such as https://github.com/ada/city-props. If the project is not at the top there, add its folder: #examples/props. |
| `version` | text or null | `null` | The exact version, such as 1.2.0. Only for an address, which needs it. |

| Result | Value | Description |
| --- | --- | --- |
| `name` | text | Its name, for other commands. |
| `version` | text | Its version. |
| `replaced` | text or null | The version that was there before. |
| `author` | text | Who made it. |
| `license` | text | What others may do with it. |
| `from` | text or null | The address that it came from, if it was no file. |
| `file` | text | Where it is now. |
| `also_installed` | a list (each: an object) | The packages that it needs and that were not there before, or in another version. |
| `also_installed[].name` | text | Its name. |
| `also_installed[].version` | text | Its version. |
| `also_installed[].replaced` | text or null | The version that was there before. |

## list-assets

Lists the materials, textures, models, sounds and music that a project can use: its own, those of its packages and those of the engine. Says where each comes from and whether anything uses it, and which files are named but missing. With the kind model, it also says how large each is and how it compares with the limits of its type, and with sound or music how long. A map places one with a line such as: model NAME at 1 2 0.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `kind` | "material" or "texture" or "model" or "sound" or "music" or null | `null` | Lists only this kind. All unless given. Only model gives the size and limits of models, and only sound and music the length of those, because all of them have to be read for it. |
| `contains` | text | `""` | Lists only what has this text in its name, in upper or lower case. |
| `skip` | a whole number of at least 0 | `0` | How many to leave out at the start, to see more than the first 1000. |

| Result | Value | Description |
| --- | --- | --- |
| `assets` | a list (each: an object) | At most 1000, sorted by kind and name. |
| `assets[].kind` | "material" or "texture" or "model" or "sound" or "music" | Its kind. |
| `assets[].name` | text | What maps, materials and other files call it. |
| `assets[].file` | text or null | The file that it comes from, or nothing if it is the engine's own. |
| `assets[].package` | text or null | The package that the file is in, or nothing if it is the project's own. |
| `assets[].used` | true or false | Whether a map, a group, a material, a model, a script or the game itself uses it. Scripts can put names together, which is not noticed. |
| `assets[].min` | a list of 3 items (each: a number) | The smallest corner of the box around the model, seen from its origin, in metres. The origin is where a map puts it. |
| `assets[].max` | a list of 3 items (each: a number) | The largest corner of that box. |
| `assets[].triangles` | a whole number of at least 0 | Triangles of the model. |
| `assets[].limits` | an object | How it compares with what the project's settings allow. |
| `assets[].limits.model_type` | "small_prop" or "character" or "held_item" or "large_object" | What the model is for: what the project's settings say, or else small_prop. |
| `assets[].limits.limit` | an object | The most that a model of this type may have. |
| `assets[].limits.limit.triangles` | a whole number from 0 to 4294967295 | How many triangles. |
| `assets[].limits.limit.texture_size` | a whole number from 0 to 4294967295 | Width and height of the largest texture, in pixels. |
| `assets[].limits.limit.bones` | a whole number from 0 to 4294967295 | How many bones. |
| `assets[].limits.now` | an object | The file as it is. |
| `assets[].limits.now.triangles` | a whole number from 0 to 4294967295 | How many triangles. |
| `assets[].limits.now.texture_size` | a whole number from 0 to 4294967295 | Width and height of the largest texture, in pixels. |
| `assets[].limits.now.bones` | a whole number from 0 to 4294967295 | How many bones. |
| `assets[].limits.before` | an object or null | What Blender gave, if import-models made the file lighter than that. |
| `assets[].limits.before.triangles` | a whole number from 0 to 4294967295 | How many triangles. |
| `assets[].limits.before.texture_size` | a whole number from 0 to 4294967295 | Width and height of the largest texture, in pixels. |
| `assets[].limits.before.bones` | a whole number from 0 to 4294967295 | How many bones. |
| `assets[].limits.over` | true or false | Whether the file is over the limit. reduce-model makes a lighter copy, except of a model with too many bones. |
| `assets[].lighter` | a list (each: an object) | What games show instead where it is far away, the less light one first. Left out if there is none that looks the same, and for a file that is such a version itself. |
| `assets[].lighter[].triangles` | a whole number of at least 0 | How many triangles it has. |
| `assets[].lighter[].file` | text or null | The file, if an artist made it. Otherwise the game makes it from the model. |
| `assets[].seconds` | a number or null | Only with the kind sound or music, and not if the file is broken: how long it lasts. |
| `count` | a whole number of at least 0 | How many there are, with those that are not shown. |
| `missing` | a list (each: an object) | Files that something names, but that are not there. At most 100. |
| `missing[].kind` | "material" or "texture" or "model" or "sound" or "music" | The kind of file. |
| `missing[].file` | text | The file that is not there. |
| `missing[].used_by` | text | What names it first. |
| `missing[].line` | a whole number of at least 0 or null | The line there, if it is known. |
| `mistakes` | a list (each: an object) | Files with mistakes. What only they use counts as not used. At most 100. |
| `mistakes[].file` | text | The map, a script, or another file such as a material. |
| `mistakes[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `mistakes[].message` | text | What is wrong. |
| `mistakes[].fix` | text or null | What to do about it, if that is known. |

## list-commands

Lists every command with its description, input and result.

Read-only.

Input: an empty object.

| Result | Value | Description |
| --- | --- | --- |
| `commands` | a list (each: an object) | Every command, sorted by name. |
| `commands[].name` | text | Name to call the command by. |
| `commands[].description` | text | What the command does. |
| `commands[].effect` | "read_only" or "changes_project" or "needs_confirmation" | Whether the command only reads, changes the project, or needs confirmation. |
| `commands[].input_schema` | any value | JSON Schema of the input, which is always an object. |
| `commands[].result_schema` | any value | JSON Schema of the result. |

## list-entity-types

Lists the types of entities that a map can use, such as doors and lifts, with their properties and what each of them allows. Includes those that the scripts of the project and its packages define, and names these scripts.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. Only what the engine has unless given. |

| Result | Value | Description |
| --- | --- | --- |
| `types` | a list (each: an object) | Every type, sorted by name. Besides its properties, every entity can have a name. |
| `types[].name` | text | What follows the word entity in a map. |
| `types[].description` | text | What it does. |
| `types[].needs_shapes` | true or false | Whether it does nothing without shapes that name it. |
| `types[].can_be_activated` | true or false | Whether others can activate it, by its name. |
| `types[].script` | text or null | The file of the script that defines it, for read-file. Left out if a module of the engine does. |
| `types[].package` | text or null | The package that this script comes from, if it is not the project's own. |
| `types[].icon` | text or null | What the editor marks it with. |
| `types[].properties` | a list (each: an object) | What a map can choose. |
| `types[].properties[].name` | text | Its name. |
| `types[].properties[].description` | text | What it means. |
| `types[].properties[].kind` | text | The kind of value. |
| `types[].properties[].default` | text | The value unless a map gives another, as a map writes it. |
| `types[].properties[].is_links` | true or false | Whether it names entities that this one activates. |
| `types[].properties[].choices` | a list (each: an object) | The only texts that a map can write, if there are any. |
| `types[].properties[].choices[].name` | text | As a map writes it. |
| `types[].properties[].choices[].description` | text | What it means. |
| `types[].properties[].unit` | text or null | What the number counts, such as m, m/s, s or degrees. |
| `types[].properties[].min` | a number or null | The smallest number that makes sense, also for each part of a vector. |
| `types[].properties[].max` | a number or null | The largest one. |
| `types[].properties[].step` | a number or null | By how much the number usually changes. |
| `types[].properties[].meaning` | text or null | What it stands for: a material, a sound, music, a color from 0 to 255, a place in the map, a way from the entity to somewhere else, or facing, which is a direction in degrees. |
| `types[].shared` | a list (each: text) | The properties that view scripts can read with shared_value, also those that a map can't choose. |
| `mistakes` | a list (each: text) | Scripts that were left out because of a mistake. |

## list-files

Lists the texts of a project besides its maps and groups: isotope.toml, settings.toml, and the menus, controls, texts, scripts, item scripts, view scripts, materials and surfaces. With a map, only those that it uses: the scripts of its entities and what they name, its view scripts, menus, controls and materials, and what every map needs.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text or null | `null` | Lists only the files that this map uses, such as maps/start.map. Scripts can put names together, so what only those name can be missing. |

| Result | Value | Description |
| --- | --- | --- |
| `files` | a list (each: an object) | Sorted by name. |
| `files[].file` | text | The file, as the other commands take it. |
| `files[].package` | text or null | The package that it comes from, if it is not the project's own. Such a file can't be changed, but one of the project with the same name takes its place. |

## list-groups

Lists the groups of a project: parts of maps that were saved to be used again.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |

| Result | Value | Description |
| --- | --- | --- |
| `groups` | a list (each: text) | All groups, sorted by name, such as groups/table.group. |

## list-maps

Lists the maps of a project, or those of the engine itself.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. The engine's own maps unless given. |

| Result | Value | Description |
| --- | --- | --- |
| `start_map` | text | The map that opens first. |
| `maps` | a list (each: text) | All maps, sorted by name. |

## list-materials

Lists the names that can follow texture in a map: materials and textures of the project, and those of the engine. An agent that connected can also get small pictures of some with pictures.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. Only what the engine has unless given. |
| `pictures` | a list of at most 16 items (each: text) | `[]` | Shows small pictures of the materials with these names, such as crate. Only for agents that connect. |

| Result | Value | Description |
| --- | --- | --- |
| `materials` | a list (each: an object) | Every name, sorted. |
| `materials[].name` | text | What follows the word texture in a map. |
| `materials[].file` | text or null | The file that it comes from, or nothing if it is the engine's own. |
| `materials[].surface` | text or null | What it is made of, for sounds and pieces, if that is known. |
| `materials[].see_through` | true or false | Whether players can see through it or parts of it. |
| `materials[].gives_light` | true or false | Whether it lights up what is around it. |
| `materials[].problem` | text or null | What is wrong with it. |

## list-packages

Lists the packages of a project, and what is wrong with them.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |

| Result | Value | Description |
| --- | --- | --- |
| `packages` | a list (each: an object) | Sorted by name. |
| `packages[].name` | text | Its name. |
| `packages[].version` | text | The version that the project needs. |
| `packages[].author` | text or null | Who made it, if it can be read. |
| `packages[].license` | text or null | What others may do with it, if it can be read. |
| `packages[].from` | text or null | The address that it came from, if it was no file. |
| `packages[].needs` | a list (each: an object) | The packages that it needs. |
| `packages[].needs[].name` | text | Its name. |
| `packages[].needs[].version` | text | The exact version. |
| `packages[].problem` | an object or null | Why it stops the project from opening. |
| `packages[].problem.file` | text | The map, a script, or another file such as a material. |
| `packages[].problem.line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `packages[].problem.message` | text | What is wrong. |
| `packages[].problem.fix` | text or null | What to do about it, if that is known. |
| `files` | a list (each: text) | Package files beside the projects, which install-package can take. |

## list-projects

Lists the folders of the projects that commands can reach.

Read-only.

Input: an empty object.

| Result | Value | Description |
| --- | --- | --- |
| `projects` | a list (each: text) | Names of their folders. |

## list-scripts

Lists the scripts that a map uses: those that define its entities, with these entities, and the view scripts that run on it. Then those that it doesn't use, and those with mistakes. read-file shows any of them.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text or null | `null` | The map, such as maps/start.map. The one that opens first unless given. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `scripts` | a list (each: an object) | Those that define the type of an entity in the map, sorted by type. |
| `scripts[].file` | text | The file, for read-file. |
| `scripts[].package` | text or null | The package that it comes from, if it is not the project's own. Such a file can't be changed. |
| `scripts[].type` | text | The type of entity that it defines. |
| `scripts[].description` | text | What this type does. |
| `scripts[].count` | a whole number of at least 0 | How many entities of this type the map has. |
| `scripts[].entities` | a list (each: an object) | The first 50 of them. |
| `scripts[].entities[].name` | text or null | Its name, if it has one. |
| `scripts[].entities[].line` | a whole number of at least 0 or null | Its line in the map. |
| `view_scripts` | a list (each: an object) | Those that run on this map in the game of each player. |
| `view_scripts[].file` | text | The file, for read-file. |
| `view_scripts[].package` | text or null | The package that it comes from, if it is not the project's own. Such a file can't be changed. |
| `unused` | a list (each: an object) | The other scripts and view scripts. Those that work can still make entities on this map if another script creates one. At most 200. |
| `unused[].file` | text | The file, for read-file. |
| `unused[].package` | text or null | The package that it comes from, if it is not the project's own. Such a file can't be changed. |
| `mistakes` | a list (each: an object) | Scripts that are left out because of a mistake. At most 200. |
| `mistakes[].file` | text | The file, for read-file. |
| `mistakes[].package` | text or null | The package that it comes from, if it is not the project's own. Such a file can't be changed. |
| `mistakes[].line` | a whole number of at least 0 or null | Its line, if it is known. |
| `mistakes[].message` | text | What is wrong. |

## list-texts

Lists the texts of a project that players read, with their translations: those of menus, controls, settings and scripts, and what the engine itself says. Finds only texts that scripts have between quotes.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `language` | text or null | `null` | Shows only this language, such as de, even if there is no file for it yet. All unless given. |
| `missing` | true or false | `false` | Lists only what has no translation in one of the languages shown. |
| `skip` | a whole number of at least 0 | `0` | How many to leave out at the start, to see more than the first 1000. |

| Result | Value | Description |
| --- | --- | --- |
| `written_in` | text | The language that the game is written in, or original if isotope.toml doesn't say which it is. |
| `languages` | a list (each: an object) | Those that it is translated to. |
| `languages[].language` | text | The name of its file, without the folder and the ending. |
| `languages[].name` | text or null | What players choose, or nothing if there is no file yet. |
| `languages[].missing` | a whole number of at least 0 | How many texts have no translation. |
| `texts` | a list (each: an object) | At most 1000. Each is there once, where it was found first. |
| `texts[].text` | text | As it is written, which is what belongs on the left side. |
| `texts[].file` | text or null | The file with it, or nothing if it is the engine's own. |
| `texts[].line` | a whole number of at least 0 or null | The line there, if it is known. |
| `texts[].translations` | an object (each value: text) | What players read instead, by language. |
| `count` | a whole number of at least 0 | How many there are, with those that are not shown. |
| `mistakes` | a list (each: an object) | Files with mistakes. Their texts are missing here. At most 100. |
| `mistakes[].file` | text | The map, a script, or another file such as a material. |
| `mistakes[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `mistakes[].message` | text | What is wrong. |
| `mistakes[].fix` | text or null | What to do about it, if that is known. |

## list-things

Lists what is in a map as data: the line, values, place and size of each shape, model, light, entity and so on, also after it was turned, and which entities start which. Use it to find things by what they are, with filters that combine. Use find-in-map to ask what is at a place or in a direction, and read-map for the lines as they are written.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. The engine's own maps unless given. |
| `map` | text or null | `null` | The map, such as maps/start.map. The one that opens first unless given. |
| `kind` | text or null | `null` | Only this kind: the first word of a line, such as box, model, light, sprite, mark, spawn, water or entity, or shape for every solid shape. |
| `type` | text or null | `null` | Only entities of this type, such as door. |
| `name` | text or null | `null` | Only entities with this in their name, in small or capital letters. |
| `material` | text or null | `null` | Only what uses this material, also on a single side. |
| `lines` | a list from 1 to 1000 items (each: a whole number of at least 0) or null | `null` | Only these lines. |
| `inside` | a list of 2 items (each: a list of 3 items (each: a number)) or null | `null` | Only what is at least partly in this box: two opposite corners, in metres. What only touches it doesn't count. |
| `belongs_to` | text or null | `null` | Only the shapes, models, marks, lights and forces of the entity with this name. |
| `details` | true or false | `false` | Also says what counts for all that the lines don't say. |
| `skip` | a whole number of at least 0 | `0` | How many to leave out at the start, as next says. |
| `limit` | a whole number from 1 to 200 | `200` | How many to list at most. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names this version of the map, for the command that changes it. |
| `count` | a whole number of at least 0 | How many things there are with these filters. |
| `things` | a list (each: an object) | They, in the order of their lines. What has nothing to say is left out. |
| `things[].line` | a whole number of at least 0 | Its line in the map. |
| `things[].kind` | text | The first word of the line. |
| `things[].type` | text or null | The type of an entity, such as door. |
| `things[].name` | text or null | The name of an entity. |
| `things[].entity` | an object or null | The entity that the shape, model, mark, light or force belongs to. All but lights move with it, and are here where the map puts them. Lights are only switched by it, and so are water and forces with `switch` alone. |
| `things[].entity.type` | text | Its type, such as door. |
| `things[].entity.name` | text or null | Its name. |
| `things[].entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `things[].values` | an object | What the line says, by name and as a map writes it. A name and an owner are above. |
| `things[].sides` | a list (each: an object) | What single sides have of their own. |
| `things[].sides[].side` | text | Such as +x or slope, as before the shape was turned. |
| `things[].sides[].texture` | text or null | Its material. |
| `things[].sides[].tile` | text or null | How many metres one copy of it covers. |
| `things[].sides[].shift` | text or null | How far it is moved. |
| `things[].corners` | a list (each: a list of 3 items (each: a number)) | The corners of a shape that is made from points. |
| `things[].defaults` | an object | With details: what counts because the line says nothing else. |
| `things[].automatic` | an object | With details: what happens without values that depend on something else. |
| `things[].bounds` | a list of 2 items (each: a list of 3 items (each: a number)) or null | The lowest and the highest corner of the upright box around it, after it was turned. Left out for a point, such as a light, or a model whose file is missing. |
| `things[].middle` | a list of 3 items (each: a number) or null | The middle of bounds, or the point. |
| `things[].size` | a list of 3 items (each: a number) or null | How large bounds is along x, y and z. |
| `things[].shapes` | a list (each: a whole number of at least 0) | The lines of the shapes, models, marks, lights and forces of an entity, and of the forces and the water that it switches. |
| `things[].links_to` | a list (each: an object) | The entities that this one refers to, such as those it starts. |
| `things[].links_to[].property` | text | The property that says so, of the entity that refers. |
| `things[].links_to[].name` | text or null | The name of the other entity. |
| `things[].links_to[].line` | a whole number of at least 0 or null | The line of the other entity. |
| `things[].linked_from` | a list (each: an object) | The entities that refer to this one. |
| `things[].linked_from[].property` | text | The property that says so, of the entity that refers. |
| `things[].linked_from[].name` | text or null | The name of the other entity. |
| `things[].linked_from[].line` | a whole number of at least 0 or null | The line of the other entity. |
| `things[].left_out` | a whole number of at least 0 | How many shapes and links of it are not listed, because there are too many. |
| `things[].problems` | a list (each: text) | What is wrong with the entity. |
| `next` | a whole number of at least 0 or null | The skip for the rest, if there are more. |
| `unknown_problems` | a whole number of at least 0 | Problems of entities that are not listed here, because only the first 20 of the map are known. |

## measure-game

Plays a map without a window, with the moves of run-game, and says how long each module needed for a frame, what was drawn, how much memory that took, which frames were the slowest, and how good the connection was. It can make the connection bad. It draws all 60 frames of each second as fast as it can. That can be faster than real time with gl, but a second of the game can take 20 seconds with soft: so give short moves, and a smaller size. Loading the map comes on top and isn't measured. With gl, the times leave out what the graphics card does by itself.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. The engine's own maps unless given. |
| `map` | text or null | `null` | The map, such as maps/start.map. The one that opens first unless given. |
| `start` | an object or null | `null` | Where to start instead of a player start, such as to test one part of the map. |
| `start.position` | a list of 3 items (each: a number) | required | Where the eyes are, in metres, as for a screenshot. Closer to the floor, the player stands on it. |
| `start.facing` | a number from -360.0 to 360.0 | `0.0` | Direction in degrees, as in maps. |
| `start.pitch` | a number from -89.0 to 89.0 | `0.0` | How far up the player looks, in degrees. |
| `moves` | a list from 1 to 100 items (each: an object) or null | `null` | What the player does, in this order. Stands still for 3 seconds unless given. |
| `moves[].seconds` | a number from 0.0 to 600.0 or null | `null` | How long. With `to`, the longest time that it may take, which is 10 unless given. |
| `moves[].to` | a list of 2 items (each: a number from -1000.0 to 1000.0) or null | `null` | Walks straight to this place, x and y in metres, instead of `forward` and `side`. The move ends when the player stands there, or something was in the way for too long. |
| `moves[].forward` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed backwards, to 1. |
| `moves[].side` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed to the left, to 1. |
| `moves[].facing` | a number from -360.0 to 360.0 or null | `null` | Direction in degrees, as in maps. As before unless given, and at first as the spawn faces. |
| `moves[].pitch` | a number from -89.0 to 89.0 or null | `null` | How far up the player looks, in degrees. As before unless given. |
| `moves[].jump` | true or false | `false` | Holds the key to jump. |
| `moves[].duck` | true or false | `false` | Holds the key to duck. |
| `moves[].use` | true or false | `false` | Holds the key to use what the player looks at. |
| `moves[].actions` | a list of at most 16 items (each: text) | `[]` | Holds the keys of these actions that only the game knows, by their names in its controls. |
| `renderer` | text or null | `null` | The only renderer to use, such as soft, which needs no graphics card. The one in machine.toml unless given, or else the first that works. |
| `size` | a list of 2 items (each: a whole number from 100 to 4096) | `[1280,720]` | Width and height of the picture in pixels. 1280 and 720 unless given. |
| `delay` | a whole number from 0 to 1000 | `0` | Milliseconds that packets need to the server and back, as if it was far away. It counts in the time of the game, however long the frames take. |
| `loss` | a whole number from 0 to 50 | `0` | Percent of the packets that get lost each way. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map that was played first. |
| `renderer` | text | The renderer that drew it. |
| `frames` | a whole number of at least 0 | How many frames were measured. |
| `seconds` | a number | How long all of them took together, in seconds. |
| `frame` | an object | How long a whole frame took, with the time in which the program waited. |
| `frame.average` | a number | Of all frames. |
| `frame.percentile_99` | a number | Only one frame in a hundred took longer. |
| `frame.slowest` | a number | The frame that took the longest. |
| `times` | a list (each: an object) | How long each module needed in a frame, most on average first. What a module lets another one do counts for that one. `waiting` is the time until the next frame, or until the screen took the picture. |
| `times[].name` | text | The module. |
| `times[].average` | a number | Of all frames. |
| `times[].percentile_99` | a number | Only one frame in a hundred took longer. |
| `times[].slowest` | a number | The frame that took the longest. |
| `counts` | a list (each: an object) | What else modules reported, by name. |
| `counts[].name` | text | What was counted. |
| `counts[].unit` | "number" or "bytes" | Whether it is a number of things or of bytes. |
| `counts[].average` | a number | Of the frames that counted it. |
| `counts[].most` | a whole number of at least 0 | The highest in one frame. |
| `counts[].last` | a whole number of at least 0 | In the last frame that counted it. |
| `slowest` | a list (each: an object) | The slowest frames, the slowest first. |
| `slowest[].at` | a number | When it began, in seconds after the first frame. |
| `slowest[].took` | a number | How long all of it took, in milliseconds. |
| `slowest[].times` | an object (each value: a number) | How long each module needed in it. |
| `network` | an object or null | How good the connection was at the end. Missing if the game was shorter than a second or ended early. |
| `network.delay_ms` | a number or null | How long packets need to the player and back. |
| `network.lost_to_player_percent` | a number or null | How many packets got lost on the way to the player. |
| `network.lost_from_player_percent` | a number or null | How many got lost on the way to the server. |
| `network.to_player_bytes_per_second` | a number | With what encryption, UDP and IP add to each packet. |
| `network.from_player_bytes_per_second` | a number | The same in the other direction. |
| `network.corrections_per_second` | a number | How often the server put the player somewhere else than their own game did. |
| `network.farthest_correction` | a number | In metres. |
| `network.to_player_by_kind` | a list (each: an object) | What the traffic to the player is for, the largest part first. |
| `network.to_player_by_kind[].name` | text | The type of an entity, or what else it is. |
| `network.to_player_by_kind[].bytes_per_second` | a number | Its part of the traffic. |
| `warnings` | a list (each: an object) | What the game left out, such as a script with a mistake. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## place-group

Adds the lines of a group to a map. Its entities and paths get names that are still free, and the links between them follow. only_try changes nothing and shows what would happen. undo-map takes it back.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text | required | The map, such as maps/start.map. |
| `revision` | text | required | The version of the map to change, as read-map or the last change gave it. Refused if the map has changed since. |
| `group` | text | required | The file of the group, such as groups/table.group. |
| `at` | a list of 3 items (each: a number) | required | Where the middle of its lower side goes, in metres. |
| `only_try` | true or false | `false` | Changes nothing, and only says which lines the group would add. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |
| `written` | true or false | Whether the map was changed. Not if only_try was given. |
| `warnings` | a list (each: an object) | Problems with entities and textures that the map did not have before, with their new lines. Only the first 20 of the entities are compared. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |
| `solved` | a list (each: an object) | Problems that it had before and no longer has, with their old lines. |
| `solved[].file` | text | The map, a script, or another file such as a material. |
| `solved[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `solved[].message` | text | What is wrong. |
| `solved[].fix` | text or null | What to do about it, if that is known. |
| `inserted` | a list (each: an object) | Where the new lines are. Edits that only remove lines are left out. |
| `inserted[].edit` | a whole number of at least 0 | Which of the edits. The first is 0. |
| `inserted[].first` | a whole number of at least 0 | The number of its first new line. |
| `inserted[].last` | a whole number of at least 0 | The number of its last new line. |
| `preview` | an object or null | What would change. Only there with only_try. |
| `preview.line_count` | a whole number of at least 0 | How many lines the map would have. |
| `preview.removed` | a list (each: an object) | The lines that would go, with their present numbers. At most 1000. |
| `preview.removed[].line` | a whole number of at least 0 | Its number. The first line of the file is 1. |
| `preview.removed[].text` | text | What it says. |
| `preview.inserted` | a list (each: an object) | The lines that would be new, with the numbers that they would have. At most 1000. |
| `preview.inserted[].line` | a whole number of at least 0 | Its number. The first line of the file is 1. |
| `preview.inserted[].text` | text | What it says. |

## read-file

Shows the lines of one of the files that list-files or list-groups lists, with their numbers: all, a range, or only those that contain a text. Also shows files of packages, which can't be changed. show-guide explains what they mean.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `file` | text | required | The file, such as menus/main.toml, groups/table.group or isotope.toml. |
| `from` | a whole number of at least 1 | `1` | The first line to show. |
| `to` | a whole number of at least 1 or null | `null` | The last line to show. The end of the file unless given. |
| `contains` | text | `""` | Shows only lines with this text in them, such as entity or crate. Capital and small letters count as the same. |

| Result | Value | Description |
| --- | --- | --- |
| `file` | text | The file. |
| `package` | text or null | The package that it comes from. Then it can't be changed, but one of the project with the same name takes its place, or a script with the same type. |
| `revision` | text | Names this version of the file, for the command that edits it. |
| `line_count` | a whole number of at least 0 | How many lines the whole file has. |
| `lines` | a list (each: an object) | The lines that were asked for. |
| `lines[].line` | a whole number of at least 0 | Its number. The first line of the file is 1. |
| `lines[].text` | text | What it says. |
| `next` | a whole number of at least 0 or null | Where to read on, if there were more than 1000 lines. |
| `none_because` | text or null | Why no line is shown, if none is: which file and lines were searched for which text. |

## read-map

Shows the lines of a map with their numbers: all, a range, or only those that contain a text. Each line is one shape, light, entity or other statement; show-guide explains them.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. The engine's own maps unless given. |
| `map` | text or null | `null` | The map, such as maps/start.map. The one that opens first unless given. |
| `from` | a whole number of at least 1 | `1` | The first line to show. |
| `to` | a whole number of at least 1 or null | `null` | The last line to show. The end of the file unless given. |
| `contains` | text | `""` | Shows only lines with this text in them, such as entity or crate. Capital and small letters count as the same. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names this version of the file, for the command that edits it. |
| `line_count` | a whole number of at least 0 | How many lines the whole file has. |
| `lines` | a list (each: an object) | The lines that were asked for. |
| `lines[].line` | a whole number of at least 0 | Its number. The first line of the file is 1. |
| `lines[].text` | text | What it says. |
| `next` | a whole number of at least 0 or null | Where to read on, if there were more than 1000 lines. |
| `none_because` | text or null | Why no line is shown, if none is: which file and lines were searched for which text. |

## redo-file

Makes the last change again that undo-file took back.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `file` | text | required | The file, such as menus/main.toml. |

| Result | Value | Description |
| --- | --- | --- |
| `file` | text | The file. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |
| `warnings` | a list (each: an object) | Parts that don't work yet, such as names of files that are still missing: all in this file, and what the change broke in others. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## redo-map

Makes the last change again that undo-map took back.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text | required | The map, such as maps/start.map. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |

## reduce-model

Makes a lighter copy of a model with too many triangles or too large textures, within the limits of its type. Never changes the model itself.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `model` | text | required | The model, such as models/guard-full.glb. It stays as it is. |
| `output` | text | required | The new file, such as my-game/models/guard.glb. Never replaces one. It has only what the engine reads, so no normal maps, for example. |

| Result | Value | Description |
| --- | --- | --- |
| `model` | text | The model that was read. |
| `output` | text or null | The new file. None if the model is within its limits, because then it can be used as it is. |
| `model_type` | "small_prop" or "character" or "held_item" or "large_object" | What the model is for: what the project's settings say about the new file or else about the model, or else small_prop. |
| `limit` | an object | The most that a model of this type may have. |
| `limit.triangles` | a whole number from 0 to 4294967295 | How many triangles. |
| `limit.texture_size` | a whole number from 0 to 4294967295 | Width and height of the largest texture, in pixels. |
| `limit.bones` | a whole number from 0 to 4294967295 | How many bones. |
| `before` | an object | The model that was read. |
| `before.triangles` | a whole number of at least 0 | How many triangles. |
| `before.points` | a whole number of at least 0 | Points of all triangles. One counts several times where its material, its normal or its place on the texture changes. |
| `before.textures` | a list (each: a list of 2 items (each: a whole number from 0 to 4294967295)) | Width and height of each texture, in pixels. |
| `before.bones` | a whole number of at least 0 | How many bones. They are never removed. |
| `before.animations` | a whole number of at least 0 | How many animations. |
| `before.bytes` | a whole number of at least 0 | Size of the file. |
| `after` | an object | The new file, or the same as before without one. |
| `after.triangles` | a whole number of at least 0 | How many triangles. |
| `after.points` | a whole number of at least 0 | Points of all triangles. One counts several times where its material, its normal or its place on the texture changes. |
| `after.textures` | a list (each: a list of 2 items (each: a whole number from 0 to 4294967295)) | Width and height of each texture, in pixels. |
| `after.bones` | a whole number of at least 0 | How many bones. They are never removed. |
| `after.animations` | a whole number of at least 0 | How many animations. |
| `after.bytes` | a whole number of at least 0 | Size of the file. |
| `warning` | text or null | What its author should know, although it works. |

## remove-package

Takes a package out of a project. The user must confirm it if maps, groups, materials, models, scripts or other packages still use it.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `package` | text | required | The name of the package, as list-packages shows it. |

| Result | Value | Description |
| --- | --- | --- |
| `used_by` | a list (each: an object) | What still names something that was in the package. |
| `used_by[].file` | text | The map, the script or another file. |
| `used_by[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `used_by[].uses` | text | What it uses. |

## rename-file

Gives a map, a group or a file that list-files lists another name in the same folder. isotope.toml and the menus then name the new one. Says where scripts, maps and groups may still name the old one. Never replaces a file. Rename it back to undo this.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `file` | text | required | The file, such as maps/start.map, groups/table.group or menus/main.toml. |
| `to` | text | required | The new file in the same folder, such as maps/cellar.map. There must be none yet. |

| Result | Value | Description |
| --- | --- | --- |
| `file` | text | The new file. |
| `revision` | text | Names its version, for the next change. |
| `keeps_history` | true or false | Whether its earlier versions came along, so that they can still be undone. Not if there was once another file with the new name, whose versions are kept. |
| `changed` | a list (each: an object) | The files that now name the new one, with their new versions. |
| `changed[].file` | text | The file. |
| `changed[].revision` | text | Names its version, for the next change. |
| `mentions` | a list (each: an object) | Places that name the old file, or say the same word and mean something else. They were not changed. At most 100. |
| `mentions[].file` | text | The file. |
| `mentions[].line` | a whole number of at least 0 or null | Its line, if it is known. |
| `warnings` | a list (each: an object) | What worked until now. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## replay-game

Plays a recorded game again without a window, faster than real time, and says whether it goes on as it did, or else the first moment that is different. Recordings come from isotope-game and isotope-server with --record.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `file` | text | required | The file, such as recordings/start-2027-01-31-183000.recording. |
| `folder` | text or null | `null` | Name of the project's folder that the game belongs to. The engine's own maps unless given. |
| `must_match` | true or false | `false` | Fail if anything is different, such as in an automatic test. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map that was played. |
| `seconds` | a number | How long the game was. |
| `recorded_with` | text | The version of the engine that recorded it. |
| `recorded_on` | text | The system that recorded it. |
| `difference` | an object or null | The first moment that is different, if there is one. |
| `difference.seconds` | a number | From the start of the game. |
| `difference.tick` | a whole number from 0 to 4294967295 | Ticks from the start of the game. The first one is 1. |
| `difference.what` | "players" or "world" | What is different then. |
| `farthest` | a number or null | How far a player was at most from where they were in the recording, in metres. This is compared once a second. Missing if someone else was there. |
| `texts_left_out` | a whole number from 0 to 4294967295 | Texts of players that the recording leaves out. Scripts may have read them. |
| `names_left_out` | a whole number from 0 to 4294967295 | Players whose names the recording leaves out. They have other ones now, which scripts may have read. |
| `doubts` | a list (each: text) | What is not as it was for the recording, and can make a difference. |
| `warnings` | a list (each: an object) | Mistakes in the files of the project. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## run-game

Plays a map without a window, faster than real time, and says where the player got and what happened: which entities were activated, moved, came to rest, broke or were removed, which lights went on or out, which scripts failed, what they wrote with log and on the screens of the players, and what the use key reached. Several players can play together, and wait for each other and for what happens. Moves can wait for places and for values of entities and write into the chat, the server can have rules, and the game follows scripts to other maps.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text or null | `null` | Name of the project's folder. The engine's own maps unless given. |
| `map` | text or null | `null` | The map, such as maps/start.map. The one that opens first unless given. |
| `start` | an object or null | `null` | Where to start instead of a player start, such as to test one part of the map. |
| `start.position` | a list of 3 items (each: a number) | required | Where the eyes are, in metres, as for a screenshot. Closer to the floor, the player stands on it. |
| `start.facing` | a number from -360.0 to 360.0 | `0.0` | Direction in degrees, as in maps. |
| `start.pitch` | a number from -89.0 to 89.0 | `0.0` | How far up the player looks, in degrees. |
| `moves` | a list from 1 to 1000 items (each: an object) or null | `null` | What the player does, in this order. Stands still for 3 seconds unless given. |
| `moves[].seconds` | a number from 0.0 to 600.0 or null | `null` | How long. With `to`, the longest time that it may take, which is 10 unless given. |
| `moves[].to` | a list of 2 items (each: a number from -1000.0 to 1000.0) or null | `null` | Walks straight to this place, x and y in metres, instead of `forward` and `side`. The move ends when the player stands there, or something was in the way for too long. |
| `moves[].forward` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed backwards, to 1. |
| `moves[].side` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed to the left, to 1. |
| `moves[].facing` | a number from -360.0 to 360.0 or null | `null` | Direction in degrees, as in maps. As before unless given, and at first as the spawn faces. |
| `moves[].pitch` | a number from -89.0 to 89.0 or null | `null` | How far up the player looks, in degrees. As before unless given. |
| `moves[].jump` | true or false | `false` | Holds the key to jump. |
| `moves[].duck` | true or false | `false` | Holds the key to duck. |
| `moves[].use` | true or false | `false` | Holds the key to use what the player looks at. |
| `moves[].actions` | a list of at most 16 items (each: text) | `[]` | Holds the keys of these actions that only the game knows, by their names in its controls. |
| `moves[].until` | an object or null | `null` | The move ends as soon as this is so, but after `seconds` at the latest, which is 10 unless given. Meanwhile, the player stands or does what the rest of the move says. |
| `moves[].until.entity` | text or null | `null` | The name of an entity. If several have it, one of them is enough. |
| `moves[].until.is` | "activated" or "pressed" or "moved" or "rested" or "broke" or "failed" or "logged" or "removed" or "lit" or "dark" or "sounding" or "silent" or null | `null` | What has to happen to the entity, as in the events of the result. |
| `moves[].until.from_now` | true or false | `false` | Only counts what happens to the entity after this move began. Otherwise it is enough if it happened at any time in this game. |
| `moves[].until.property` | text from 1 to 64 characters or null | optional | A property of the entity, whose value is compared with `equals`, `above` or `below`. |
| `moves[].until.equals` | true or false or a number or text or null | optional | The property has this value: a number, `true`, `false` or a text. |
| `moves[].until.above` | a number or null | optional | The property is a number above this one. |
| `moves[].until.below` | a number or null | optional | The property is a number below this one. |
| `moves[].until.player` | text or null | `null` | The name of another player. |
| `moves[].until.at` | a list from 2 to 3 items (each: a number from -1000.0 to 1000.0) or null | `null` | This player is at this place: x, y and if wanted z of their feet, in metres. With `player`, the other player is there. With `entity`, the middle of its shapes is. |
| `moves[].until.within` | a number from 0.1 to 100.0 or null | `null` | How close to the place is enough, in metres. 0.5 unless given. |
| `moves[].until.finished` | a whole number from 0 to 1000 or null | `null` | The other player has finished so many moves. 0 is as soon as they have joined. |
| `moves[].say` | text from 1 to 200 characters or null | optional | Writes this line into the chat when the move begins, as a player does. The scripts of the game decide who gets it. |
| `moves[].channel` | text of at most 32 characters or null | optional | What the game calls the kind of line that `say` writes, such as `team`. None unless given. |
| `players` | a list of at most 8 items (each: an object) | `[]` | Several players in the same game, instead of `start` and `moves`. Each has moves of their own, and everyone plays at the same time. |
| `players[].name` | text | required | What the others, the result and the game call this player. Everyone needs another name. |
| `players[].start` | an object or null | `null` | Where to start instead of a player start. |
| `players[].start.position` | a list of 3 items (each: a number) | required | Where the eyes are, in metres, as for a screenshot. Closer to the floor, the player stands on it. |
| `players[].start.facing` | a number from -360.0 to 360.0 | `0.0` | Direction in degrees, as in maps. |
| `players[].start.pitch` | a number from -89.0 to 89.0 | `0.0` | How far up the player looks, in degrees. |
| `players[].moves` | a list of at most 1000 items (each: an object) | `[]` | What this player does, in this order, while the others do their own moves. Then the player stands still, without any key, until the others are done. |
| `players[].moves[].seconds` | a number from 0.0 to 600.0 or null | `null` | How long. With `to`, the longest time that it may take, which is 10 unless given. |
| `players[].moves[].to` | a list of 2 items (each: a number from -1000.0 to 1000.0) or null | `null` | Walks straight to this place, x and y in metres, instead of `forward` and `side`. The move ends when the player stands there, or something was in the way for too long. |
| `players[].moves[].forward` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed backwards, to 1. |
| `players[].moves[].side` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed to the left, to 1. |
| `players[].moves[].facing` | a number from -360.0 to 360.0 or null | `null` | Direction in degrees, as in maps. As before unless given, and at first as the spawn faces. |
| `players[].moves[].pitch` | a number from -89.0 to 89.0 or null | `null` | How far up the player looks, in degrees. As before unless given. |
| `players[].moves[].jump` | true or false | `false` | Holds the key to jump. |
| `players[].moves[].duck` | true or false | `false` | Holds the key to duck. |
| `players[].moves[].use` | true or false | `false` | Holds the key to use what the player looks at. |
| `players[].moves[].actions` | a list of at most 16 items (each: text) | `[]` | Holds the keys of these actions that only the game knows, by their names in its controls. |
| `players[].moves[].until` | an object or null | `null` | The move ends as soon as this is so, but after `seconds` at the latest, which is 10 unless given. Meanwhile, the player stands or does what the rest of the move says. |
| `players[].moves[].until.entity` | text or null | `null` | The name of an entity. If several have it, one of them is enough. |
| `players[].moves[].until.is` | "activated" or "pressed" or "moved" or "rested" or "broke" or "failed" or "logged" or "removed" or "lit" or "dark" or "sounding" or "silent" or null | `null` | What has to happen to the entity, as in the events of the result. |
| `players[].moves[].until.from_now` | true or false | `false` | Only counts what happens to the entity after this move began. Otherwise it is enough if it happened at any time in this game. |
| `players[].moves[].until.property` | text from 1 to 64 characters or null | optional | A property of the entity, whose value is compared with `equals`, `above` or `below`. |
| `players[].moves[].until.equals` | true or false or a number or text or null | optional | The property has this value: a number, `true`, `false` or a text. |
| `players[].moves[].until.above` | a number or null | optional | The property is a number above this one. |
| `players[].moves[].until.below` | a number or null | optional | The property is a number below this one. |
| `players[].moves[].until.player` | text or null | `null` | The name of another player. |
| `players[].moves[].until.at` | a list from 2 to 3 items (each: a number from -1000.0 to 1000.0) or null | `null` | This player is at this place: x, y and if wanted z of their feet, in metres. With `player`, the other player is there. With `entity`, the middle of its shapes is. |
| `players[].moves[].until.within` | a number from 0.1 to 100.0 or null | `null` | How close to the place is enough, in metres. 0.5 unless given. |
| `players[].moves[].until.finished` | a whole number from 0 to 1000 or null | `null` | The other player has finished so many moves. 0 is as soon as they have joined. |
| `players[].moves[].say` | text from 1 to 200 characters or null | optional | Writes this line into the chat when the move begins, as a player does. The scripts of the game decide who gets it. |
| `players[].moves[].channel` | text of at most 32 characters or null | optional | What the game calls the kind of line that `say` writes, such as `team`. None unless given. |
| `players[].joins_after` | a number from 0.0 to 600.0 | `0.0` | How many seconds after the others this player begins to join. Otherwise everyone is there before the first move. |
| `players[].leaves` | true or false | `false` | Leaves the game after the last move. |
| `players[].delay` | a whole number from 0 to 1000 | `0` | Milliseconds that the packets of this player need to the server and back. For those who are there from the start, it begins with the first move. |
| `players[].loss` | a whole number from 0 to 50 | `0` | Percent of these packets that get lost each way. |
| `rules` | an object (each value: true or false or a number or text) | `{}` | The rules of the server, which its owner sets and the scripts of the game read: for each name a number, `true`, `false` or a text, as in the settings of a server. Up to 256, and none unless given. |
| `events` | an object | optional | Which of the events come back. The first 100 unless given. |
| `events.of` | a list of at most 32 items (each: text) | `[]` | Only what these entities did, by their names, or by their types for all of a type. Everything unless given. |
| `events.what` | a list (each: "activated" or "pressed" or "moved" or "rested" or "broke" or "failed" or "logged" or "removed" or "lit" or "dark" or "sounding" or "silent") | `[]` | Only these kinds, as in `what`. All unless given. |
| `events.limit` | a whole number from 0 to 1000 or null | `null` | How many at most. 100 unless given. |
| `events.newest` | true or false | `false` | The last ones instead of the first. |
| `places_of` | a list of at most 32 items (each: text) | `[]` | Names of entities whose places at the end of the game are wanted, in `places`. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map that was played. |
| `start` | an object | Where the player appeared. Only with one player. |
| `start.position` | a list of 3 items (each: a number) | The middle of the feet, in metres. |
| `start.on_ground` | true or false | Whether the player stands on something. |
| `start.surface` | text or null | What that is made of, if its material says so. Sounds and effects will depend on it. |
| `start.reached` | true or false or null | Whether the player got to the place in `to`. Missing for other moves. |
| `start.used` | an object or null | What the use key reached when the move pressed it. Missing for moves without `use`. |
| `start.used.reached` | text or null | The entity that heard of the key, by its name, or its type if it has none. Whether it reacts is up to its logic. Nothing if the key reached none. |
| `start.used.why` | text or null | Why it reached nothing. |
| `start.said` | true or false or null | Whether the line of `say` went on its way to the server. If not, too many lines of this player still waited for it. Missing for moves without `say`. |
| `after` | a list (each: an object) | Where the player was after each move: the last 100. Only with one player. |
| `after[].position` | a list of 3 items (each: a number) | The middle of the feet, in metres. |
| `after[].on_ground` | true or false | Whether the player stands on something. |
| `after[].surface` | text or null | What that is made of, if its material says so. Sounds and effects will depend on it. |
| `after[].reached` | true or false or null | Whether the player got to the place in `to`. Missing for other moves. |
| `after[].used` | an object or null | What the use key reached when the move pressed it. Missing for moves without `use`. |
| `after[].used.reached` | text or null | The entity that heard of the key, by its name, or its type if it has none. Whether it reacts is up to its logic. Nothing if the key reached none. |
| `after[].used.why` | text or null | Why it reached nothing. |
| `after[].said` | true or false or null | Whether the line of `say` went on its way to the server. If not, too many lines of this player still waited for it. Missing for moves without `say`. |
| `after[].happened` | true or false or null | Whether what the move waited for was so. Missing for moves without `until`. |
| `after_left_out` | a whole number of at least 0 | How many moves came before those, which is the number of the first move in `after`. |
| `missed` | a list (each: an object) | Moves that didn't get to their place, or waited for something that didn't happen in time: the first 50. With several players, it is empty if everything went as planned. With one, it lists only moves that waited, and is missing without any. |
| `missed[].player` | text | Whose move it was. Missing with one player. |
| `missed[].move` | a whole number of at least 0 | Which one, counted from 0 as in `after`, and from `after_left_out` if that has it. |
| `missed[].message` | text | What was missing, in up to 300 characters. |
| `missed_left_out` | a whole number of at least 0 | How many more moves missed. |
| `players` | a list (each: an object) | What became of each player, in the order of the input. Only with several players. |
| `players[].name` | text | The name of the player. |
| `players[].joined` | a number | When the player appeared, in seconds after the first move of the game began. |
| `players[].start` | an object | Where that was. |
| `players[].start.position` | a list of 3 items (each: a number) | The middle of the feet, in metres. |
| `players[].start.on_ground` | true or false | Whether the player stands on something. |
| `players[].start.surface` | text or null | What that is made of, if its material says so. Sounds and effects will depend on it. |
| `players[].start.reached` | true or false or null | Whether the player got to the place in `to`. Missing for other moves. |
| `players[].start.used` | an object or null | What the use key reached when the move pressed it. Missing for moves without `use`. |
| `players[].start.used.reached` | text or null | The entity that heard of the key, by its name, or its type if it has none. Whether it reacts is up to its logic. Nothing if the key reached none. |
| `players[].start.used.why` | text or null | Why it reached nothing. |
| `players[].start.said` | true or false or null | Whether the line of `say` went on its way to the server. If not, too many lines of this player still waited for it. Missing for moves without `say`. |
| `players[].after` | a list (each: an object) | How it was after each move: the last 100. |
| `players[].after[].seconds` | a number | When the move ended, in seconds after the first move of the game began. |
| `players[].after[].position` | a list of 3 items (each: a number) | The middle of the feet, in metres. |
| `players[].after[].on_ground` | true or false | Whether the player stands on something. |
| `players[].after[].surface` | text or null | What that is made of, if its material says so. Sounds and effects will depend on it. |
| `players[].after[].reached` | true or false or null | Whether the player got to the place in `to`. Missing for other moves. |
| `players[].after[].used` | an object or null | What the use key reached when the move pressed it. Missing for moves without `use`. |
| `players[].after[].used.reached` | text or null | The entity that heard of the key, by its name, or its type if it has none. Whether it reacts is up to its logic. Nothing if the key reached none. |
| `players[].after[].used.why` | text or null | Why it reached nothing. |
| `players[].after[].said` | true or false or null | Whether the line of `say` went on its way to the server. If not, too many lines of this player still waited for it. Missing for moves without `say`. |
| `players[].after[].happened` | true or false or null | Whether what the move waited for was so. Missing for moves without `until`. |
| `players[].after[].item` | text or null | The item that the player holds. |
| `players[].after[].carries` | text or null | The entity that the player carries, by its name, or its type if it has none. |
| `players[].after[].controls` | text or null | The entity that the player controls, in the same way. |
| `players[].after_left_out` | a whole number of at least 0 | How many moves came before those, which is the number of the first move in `after`. |
| `players[].left` | a number or null | When the player left, if they did. |
| `events` | a list (each: an object) | What entities did, in the order of time. The first 100, unless `events` in the input chooses others. |
| `events[].seconds` | a number | How long after the player appeared. 0 for what happened before. |
| `events[].what` | "activated" or "pressed" or "moved" or "rested" or "broke" or "failed" or "logged" or "removed" or "lit" or "dark" or "sounding" or "silent" | What the entity did. |
| `events[].name` | text or null | Its name, if it has one. |
| `events[].type` | text | Its type. |
| `events[].line` | a whole number of at least 0 or null | Its line in the map. Not known for what a script made. |
| `events[].offset` | a list of 3 items (each: a number) or null | How far it is from where the map puts it, in metres, when it began to move or came to rest. |
| `events[].message` | text or null | Why it failed, what its script wrote, how its lights shine if they flicker, or what sounds and how loud, from 0 to 1. |
| `events[].player` | text or null | Who used, touched, struck or started it last, themselves or through a link. Only with several players. |
| `event_count` | a whole number of at least 0 | How many events there were, also those that the input did not ask for. |
| `events_left_out` | a whole number of at least 0 | How many events the input asked for that are not listed. |
| `texts` | a list (each: an object) | What the server wrote on the screen of a player, in the order of time: the first 50. Each is listed when it arrives or changes. |
| `texts[].seconds` | a number | When it arrived, in seconds after the first move of the game began. |
| `texts[].player` | text or null | Who got it. Only with several players. |
| `texts[].place` | text | `message` for a line of `show_message`, `chat` for one of `send_text`, or where `show_text` keeps it, such as `top left`. |
| `texts[].text` | text or null | What it says. Nothing if a place of `show_text` became empty again. |
| `texts[].from` | text or null | The player who wrote a line of the chat, if one did. |
| `texts[].channel` | text or null | What the game calls this kind of line in the chat, if it has a name. |
| `texts_left_out` | a whole number of at least 0 | How many more texts there were. |
| `places` | a list (each: an object) | Where the entities of `places_of` were at the end. |
| `places[].name` | text | The name that was asked for. |
| `places[].missing` | true or false | True if nothing has this name at the end. |
| `places[].position` | a list of 3 items (each: a number) or null | The middle of the box around its shapes, in metres. Nothing without shapes. |
| `places[].turn` | a number or null | How far it is turned to the left from how the map puts it, seen from above, in degrees. Missing if it is not turned. |
| `places[].path` | text or null | The path that it follows. |
| `places[].distance` | a number or null | How far along that path it is, in metres. |
| `maps` | a list (each: an object) | The maps that a script asked for with `change_map`, in the order of time: the first 16. Missing if none did. |
| `maps[].seconds` | a number | When, in seconds after the first move of the game began. |
| `maps[].map` | text | The map, as the script named it. From then on, the game went on there, as on a server: with all players, who began at its player starts without what they held, with the rules and with what scripts keep. |
| `maps[].place` | text or null | The entity where the script wanted the player to appear. That only counts in a game that someone plays alone, not on a server and not here. |
| `maps[].failed` | text or null | Why the game stayed on the map that it was on, if it did. It does not try this map again. |
| `maps_left_out` | a whole number of at least 0 | How often a script asked for another map after those. |
| `warnings` | a list (each: an object) | What the game left out, such as a script with a mistake, and players who did not begin where `start` said. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## save-group

Saves lines of a map as a group in a new file, to place it again in any map of the project: shapes, models, water, ladders, forces, lights, sprites, marks, player starts, paths and entities. A shape, model, mark or light brings the entity that it belongs to.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text | required | The map, such as maps/start.map. |
| `revision` | text | required | The version that the line numbers are from, as read-map or the last change gave it. Refused if the map has changed since. |
| `lines` | a list of at least 1 items (each: a whole number of at least 0) | required | The numbers of the lines to save. |
| `group` | text | required | The new file, such as groups/table.group. |

| Result | Value | Description |
| --- | --- | --- |
| `group` | text | The new file. |
| `lines` | a list (each: text) | What it says. The point 0 0 0 is where the group gets placed. |

## screenshot

Compiles a map and saves pictures of it as new PNG files, if wanted while a game plays. Needs no graphics card.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `output` | text or null | `null` | The new file, such as my-game/room.png. Never replaces one, and makes the folders inside the project that are missing. Unless given, no file is saved, for callers that get the picture with the answer, as agents do. |
| `position` | a list of 3 items (each: a number) or null | `null` | Where the camera is, in metres. Unless given, at the eyes of the player, who starts at the first spawn. From elsewhere, the player is in the picture too if there are moves. |
| `facing` | a number from -360.0 to 360.0 or null | `null` | Where the camera looks, in degrees, as in maps. As the player does unless given. |
| `pitch` | a number from -89.0 to 89.0 | `0.0` | How far up the camera looks, in degrees. |
| `camera` | text or null | `null` | The camera to see the player with, instead of a position: first_person, follow or shoulder. Then `facing` and `pitch` are where the player looks, and the picture has a crosshair. |
| `player` | text or null | `null` | With several players, whose eyes the picture is from, or whom the camera of the game follows. The first one unless given. |
| `menu` | text or null | `null` | A menu of the project that is open over the game in this picture, such as pause for the file menus/pause.toml. It shows the players and messages of the game. |
| `folder` | text or null | `null` | Name of the project's folder. The engine's own maps unless given. |
| `map` | text or null | `null` | The map, such as maps/start.map. The one that opens first unless given. |
| `start` | an object or null | `null` | Where the player starts instead of a player start, as in run-game. |
| `start.position` | a list of 3 items (each: a number) | required | Where the eyes are, in metres, as for a screenshot. Closer to the floor, the player stands on it. |
| `start.facing` | a number from -360.0 to 360.0 | `0.0` | Direction in degrees, as in maps. |
| `start.pitch` | a number from -89.0 to 89.0 | `0.0` | How far up the player looks, in degrees. |
| `moves` | a list of at most 100 items (each: an object) | `[]` | What the player does first, as in run-game. Unless given, nothing in the map has moved yet. |
| `moves[].seconds` | a number from 0.0 to 600.0 or null | `null` | How long. With `to`, the longest time that it may take, which is 10 unless given. |
| `moves[].to` | a list of 2 items (each: a number from -1000.0 to 1000.0) or null | `null` | Walks straight to this place, x and y in metres, instead of `forward` and `side`. The move ends when the player stands there, or something was in the way for too long. |
| `moves[].forward` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed backwards, to 1. |
| `moves[].side` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed to the left, to 1. |
| `moves[].facing` | a number from -360.0 to 360.0 or null | `null` | Direction in degrees, as in maps. As before unless given, and at first as the spawn faces. |
| `moves[].pitch` | a number from -89.0 to 89.0 or null | `null` | How far up the player looks, in degrees. As before unless given. |
| `moves[].jump` | true or false | `false` | Holds the key to jump. |
| `moves[].duck` | true or false | `false` | Holds the key to duck. |
| `moves[].use` | true or false | `false` | Holds the key to use what the player looks at. |
| `moves[].actions` | a list of at most 16 items (each: text) | `[]` | Holds the keys of these actions that only the game knows, by their names in its controls. |
| `players` | a list of at most 8 items (each: an object) | `[]` | Several players in the same game, as in run-game, instead of `start` and `moves`. |
| `players[].name` | text | required | What the others, the result and the game call this player. Everyone needs another name. |
| `players[].start` | an object or null | `null` | Where to start instead of a player start. |
| `players[].start.position` | a list of 3 items (each: a number) | required | Where the eyes are, in metres, as for a screenshot. Closer to the floor, the player stands on it. |
| `players[].start.facing` | a number from -360.0 to 360.0 | `0.0` | Direction in degrees, as in maps. |
| `players[].start.pitch` | a number from -89.0 to 89.0 | `0.0` | How far up the player looks, in degrees. |
| `players[].moves` | a list of at most 1000 items (each: an object) | `[]` | What this player does, in this order, while the others do their own moves. Then the player stands still, without any key, until the others are done. |
| `players[].moves[].seconds` | a number from 0.0 to 600.0 or null | `null` | How long. With `to`, the longest time that it may take, which is 10 unless given. |
| `players[].moves[].to` | a list of 2 items (each: a number from -1000.0 to 1000.0) or null | `null` | Walks straight to this place, x and y in metres, instead of `forward` and `side`. The move ends when the player stands there, or something was in the way for too long. |
| `players[].moves[].forward` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed backwards, to 1. |
| `players[].moves[].side` | a number from -1.0 to 1.0 | `0.0` | From -1, full speed to the left, to 1. |
| `players[].moves[].facing` | a number from -360.0 to 360.0 or null | `null` | Direction in degrees, as in maps. As before unless given, and at first as the spawn faces. |
| `players[].moves[].pitch` | a number from -89.0 to 89.0 or null | `null` | How far up the player looks, in degrees. As before unless given. |
| `players[].moves[].jump` | true or false | `false` | Holds the key to jump. |
| `players[].moves[].duck` | true or false | `false` | Holds the key to duck. |
| `players[].moves[].use` | true or false | `false` | Holds the key to use what the player looks at. |
| `players[].moves[].actions` | a list of at most 16 items (each: text) | `[]` | Holds the keys of these actions that only the game knows, by their names in its controls. |
| `players[].moves[].until` | an object or null | `null` | The move ends as soon as this is so, but after `seconds` at the latest, which is 10 unless given. Meanwhile, the player stands or does what the rest of the move says. |
| `players[].moves[].until.entity` | text or null | `null` | The name of an entity. If several have it, one of them is enough. |
| `players[].moves[].until.is` | "activated" or "pressed" or "moved" or "rested" or "broke" or "failed" or "logged" or "removed" or "lit" or "dark" or "sounding" or "silent" or null | `null` | What has to happen to the entity, as in the events of the result. |
| `players[].moves[].until.from_now` | true or false | `false` | Only counts what happens to the entity after this move began. Otherwise it is enough if it happened at any time in this game. |
| `players[].moves[].until.property` | text from 1 to 64 characters or null | optional | A property of the entity, whose value is compared with `equals`, `above` or `below`. |
| `players[].moves[].until.equals` | true or false or a number or text or null | optional | The property has this value: a number, `true`, `false` or a text. |
| `players[].moves[].until.above` | a number or null | optional | The property is a number above this one. |
| `players[].moves[].until.below` | a number or null | optional | The property is a number below this one. |
| `players[].moves[].until.player` | text or null | `null` | The name of another player. |
| `players[].moves[].until.at` | a list from 2 to 3 items (each: a number from -1000.0 to 1000.0) or null | `null` | This player is at this place: x, y and if wanted z of their feet, in metres. With `player`, the other player is there. With `entity`, the middle of its shapes is. |
| `players[].moves[].until.within` | a number from 0.1 to 100.0 or null | `null` | How close to the place is enough, in metres. 0.5 unless given. |
| `players[].moves[].until.finished` | a whole number from 0 to 1000 or null | `null` | The other player has finished so many moves. 0 is as soon as they have joined. |
| `players[].moves[].say` | text from 1 to 200 characters or null | optional | Writes this line into the chat when the move begins, as a player does. The scripts of the game decide who gets it. |
| `players[].moves[].channel` | text of at most 32 characters or null | optional | What the game calls the kind of line that `say` writes, such as `team`. None unless given. |
| `players[].joins_after` | a number from 0.0 to 600.0 | `0.0` | How many seconds after the others this player begins to join. Otherwise everyone is there before the first move. |
| `players[].leaves` | true or false | `false` | Leaves the game after the last move. |
| `players[].delay` | a whole number from 0 to 1000 | `0` | Milliseconds that the packets of this player need to the server and back. For those who are there from the start, it begins with the first move. |
| `players[].loss` | a whole number from 0 to 50 | `0` | Percent of these packets that get lost each way. |
| `also` | a list of at most 8 items (each: an object) | optional | More pictures from the same game. |
| `also[].after` | a whole number from 0 to 100 | required | How many of the moves come before the picture. |
| `also[].moves_of` | text or null | `null` | With several players, whose moves those are. The player whose eyes the picture is from, unless given. Two pictures after the same move are of the same moment. |
| `also[].output` | text or null | `null` | The new file, such as my-game/room.png. Never replaces one, and makes the folders inside the project that are missing. Unless given, no file is saved, for callers that get the picture with the answer, as agents do. |
| `also[].position` | a list of 3 items (each: a number) or null | `null` | Where the camera is, in metres. Unless given, at the eyes of the player, who starts at the first spawn. From elsewhere, the player is in the picture too if there are moves. |
| `also[].facing` | a number from -360.0 to 360.0 or null | `null` | Where the camera looks, in degrees, as in maps. As the player does unless given. |
| `also[].pitch` | a number from -89.0 to 89.0 | `0.0` | How far up the camera looks, in degrees. |
| `also[].camera` | text or null | `null` | The camera to see the player with, instead of a position: first_person, follow or shoulder. Then `facing` and `pitch` are where the player looks, and the picture has a crosshair. |
| `also[].player` | text or null | `null` | With several players, whose eyes the picture is from, or whom the camera of the game follows. The first one unless given. |
| `also[].menu` | text or null | `null` | A menu of the project that is open over the game in this picture, such as pause for the file menus/pause.toml. It shows the players and messages of the game. |
| `size` | a list of 2 items (each: a whole number from 100 to 4096) | `[1280,720]` | Width and height of every picture in pixels. 1280 and 720 unless given. All pictures of a call together have at most 4096 x 4096 pixels. |
| `show` | a list of at most 16 items (each: text) | `[]` | Draws lines and labels for what nobody sees in the game: collision (what players bump into), hitboxes (where lines hit the player: red is the head, orange the chest, yellow the stomach, green the arms and blue the legs), skeletons (the bones of the player), triggers (areas that do something to whoever enters them), sounds (where they began in the last seconds, those that go on and their areas), lights, paths, aim (how the server judged what players aimed at) and scripts (what the scripts draw). Modules can add others. A game runs for a fraction of a second first, and hitboxes and skeletons need a picture that the player is in. |
| `time` | a number from 0.0 to 3600.0 | `0.0` | How many seconds textures have been scrolling when the moves start. |
| `renderer` | text or null | `null` | The only renderer to use, such as soft, which needs no graphics card. The one in machine.toml unless given, or else the first that works. |
| `quality` | "preview" or "full" | `"full"` | How to calculate the light: full, as the game shows it, or preview, which is coarse and much faster. |
| `language` | text or null | `null` | Shows texts in this language of the project, such as de, or as they are written unless given. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map in the pictures. |
| `width` | a whole number from 0 to 4294967295 | Width in pixels. |
| `height` | a whole number from 0 to 4294967295 | Height in pixels. |
| `renderer` | text | The renderer that drew them. |
| `output` | text or null | The new file, if one was asked for. |
| `position` | a list of 3 items (each: a number) | Where the camera was. |
| `areas` | a whole number of at least 0 | Areas that the map was split into, along its walls. |
| `visible_areas` | a whole number of at least 0 | Areas that may be visible from the camera, in any direction. The others are not drawn. |
| `triangles` | a whole number of at least 0 | Triangles of the map. |
| `drawn_triangles` | a whole number of at least 0 | Triangles that were drawn: those in visible areas that may be in the picture. |
| `also` | a list (each: an object) | The other pictures, in the order they were asked for. |
| `also[].output` | text or null | The new file, if one was asked for. |
| `also[].position` | a list of 3 items (each: a number) | Where the camera was. |
| `also[].areas` | a whole number of at least 0 | Areas that the map was split into, along its walls. |
| `also[].visible_areas` | a whole number of at least 0 | Areas that may be visible from the camera, in any direction. The others are not drawn. |
| `also[].triangles` | a whole number of at least 0 | Triangles of the map. |
| `also[].drawn_triangles` | a whole number of at least 0 | Triangles that were drawn: those in visible areas that may be in the picture. |

## screenshot-menu

Shows a picture of a menu, and saves it as a new PNG file if asked, as the game shows it, with example saved games, servers and messages, and the settings and keys that the game chose. Needs no graphics card.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `menu` | text | required | The menu: main is the file menus/main.toml. |
| `output` | text or null | `null` | The new file, such as my-game/menu.png. Never replaces one, and makes the folders inside the project that are missing. Unless given, no file is saved, for callers that get the picture with the answer, as agents do. |
| `size` | a list of 2 items (each: a whole number from 100 to 4096) | `[1280,720]` | Width and height in pixels. 1280 and 720 unless given. |
| `focus` | a whole number from 1 to 1000 | `1` | Which of the things that people can choose has the focus, in the order that the Tab key takes. The first unless given. |
| `playing` | true or false or null | `null` | Whether a game runs behind the menu, for parts that are only there then. Unless given, only if isotope.toml names it as a pause_menu. If false, there are no messages either, as before anyone wrote something. |
| `language` | text or null | `null` | Shows texts in this language of the project, such as de, or as they are written unless given. |
| `renderer` | text or null | `null` | The only renderer to use, such as soft, which needs no graphics card. The one in machine.toml unless given, or else the first that works. |

| Result | Value | Description |
| --- | --- | --- |
| `output` | text or null | The new file, if one was asked for. |
| `playing` | true or false | Whether the menu was drawn as if a game ran behind it. |
| `renderer` | text | The renderer that drew it. |

## screenshot-model

Checks a model and saves a picture of it as a new PNG file, in a simple light. Needs no graphics card.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `model` | text | required | The model, such as models/chair.glb. |
| `output` | text or null | `null` | The new file, such as my-game/chair.png. Never replaces one, and makes the folders inside the project that are missing. Unless given, no file is saved, for callers that get the picture with the answer, as agents do. |
| `size` | a list of 2 items (each: a whole number from 100 to 4096) | `[1280,720]` | Width and height in pixels. 1280 and 720 unless given. |
| `facing` | a number from -360.0 to 360.0 | `125.0` | Where the camera looks, in degrees, as in maps: 90 shows the front of the model, which is -Y as in Blender. |
| `pitch` | a number from -89.0 to 89.0 | `-20.0` | How far up the camera looks, in degrees. It looks down unless given. |
| `zoom` | a number from 0.1 to 50.0 | `1.0` | How many times as large the model is in the picture: 2 shows the middle of it from half as far, and 0.5 leaves room around it. 1 unless given, which shows all of it. |
| `animation` | text or null | `null` | Shows the model as this animation moves it, such as walk. |
| `at` | a number from 0.0 to 3600.0 or null | `null` | How many seconds of the animation have passed. 0 unless given. |
| `hitboxes` | true or false | `false` | Shows where lines would hit a player with this model: red is the head, orange the chest, yellow the stomach, green the arms and blue the legs. |
| `renderer` | text or null | `null` | The only renderer to use, such as soft, which needs no graphics card. The one in machine.toml unless given, or else the first that works. |

| Result | Value | Description |
| --- | --- | --- |
| `model` | text | The model in the picture. |
| `output` | text or null | The new file, if one was asked for. |
| `width` | a whole number from 0 to 4294967295 | Width in pixels. |
| `height` | a whole number from 0 to 4294967295 | Height in pixels. |
| `renderer` | text | The renderer that drew it. |
| `triangles` | a whole number of at least 0 | Triangles of the model. |
| `materials` | a list (each: text) | The names of its materials. |
| `bones` | a whole number of at least 0 | How many bones it has. |
| `animations` | a list (each: an object) | Its animations. |
| `animations[].name` | text | What its author called it. |
| `animations[].seconds` | a number | How long it takes. |
| `attachments` | a list (each: text) | The points where something can be attached. |
| `hitboxes` | a list (each: an object) | If the picture shows them. |
| `hitboxes[].bone` | text or null | The bone that it follows. |
| `hitboxes[].part` | "head" or "chest" or "stomach" or "arms" or "legs" | What part of the body it is. |
| `hitboxes[].min` | a list of 3 items (each: a number) | Its smallest corner, seen from the bone. |
| `hitboxes[].max` | a list of 3 items (each: a number) | Its largest corner, seen from the bone. |
| `min` | a list of 3 items (each: a number) | The smallest corner of the box around it as shown, in metres. |
| `max` | a list of 3 items (each: a number) | The largest corner of the box around it as shown, in metres. |
| `warning` | text or null | What its author should know, although it works. |

## show-crash-reports

Says where the crash reports of the editor are, also of games that were tried out in it. Nothing is sent to anyone.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `open` | true or false | `false` | Also opens the folder on the screen of the person. |

| Result | Value | Description |
| --- | --- | --- |
| `folder` | text | Where the reports are, with the logs, and with the files of the game and the server. |
| `reports` | a list (each: text) | The names of the files there that tell about crashes of the editor, or of a game that was tried out in it. The newest is first. |

## show-guide

Explains how to make a whole small game (getting-started, the best one to begin with), how to write maps, materials, scripts, item scripts, view scripts, menus, controls, settings or translations, how games are saved and exported, what the commands do, or lists all functions that scripts can call. The texts are long. A link in them to scripts.md, for example, means the topic scripts.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `topic` | "getting-started" or "commands" or "maps" or "map-statements" or "entity-types" or "materials" or "scripts" or "script-functions" or "item-scripts" or "item-functions" or "view-scripts" or "view-functions" or "menus" or "controls" or "settings" or "translations" or "projects" or "saves" or "export" | required | What to explain. The guide projects describes the file isotope.toml. |

| Result | Value | Description |
| --- | --- | --- |
| `text` | text | The guide, in Markdown. |

## show-in-view

Shows the person something in the window of the editor: selects things there, moves the camera to them, and shows a short text beside them, such as: this wall. Use it when you ask or tell them about a place, so that they need not search for it. Give lines with the revision, or names of entities, or a position for the camera. What they selected before is no longer selected. It changes no file. The window says that an agent did it. It is refused while the person is busy there, and if they turned it off. Works only while they let agents connect in the window.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text | required | The map that is open in the window, as show-view says it. Another one can't be opened this way. |
| `revision` | text or null | `null` | The version that the line numbers are from, as show-view, read-map or the last change gave it. Needed with lines. |
| `lines` | a list of at most 100 items (each: a whole number of at least 0) | `[]` | Selects what these lines make. The light of the world, such as sun, can be selected only alone. |
| `names` | a list of at most 100 items (each: text) | `[]` | Selects the entities with these names. |
| `look` | true or false or null | `null` | Whether the camera moves to what is selected. It does unless this is false. A position, facing or pitch counts instead. |
| `position` | a list of 3 items (each: a number) or null | `null` | Puts the camera exactly here, in metres. |
| `facing` | a number from -360.0 to 360.0 or null | `null` | Turns the camera, in degrees, as screenshot does. As it is unless given. |
| `pitch` | a number from -89.0 to 89.0 or null | `null` | How far up the camera looks, in degrees. As it is unless given. |
| `say` | text of at most 200 characters or null | `null` | What the person reads there, in one line. |

| Result | Value | Description |
| --- | --- | --- |
| `revision` | text | The version of the map in the window, which the lines are from. |
| `selection` | a list (each: an object) | What is selected now, at most the last 100 things. |
| `selection[].kind` | "shape" or "model" or "light" or "spawn" or "entity" | What it is. |
| `selection[].line` | a whole number of at least 0 or null | Its line in the map. |
| `selection[].text` | text or null | What that line says. |
| `selection[].entity` | an object or null | The entity that the shape or model belongs to, or that it is. |
| `selection[].entity.type` | text | Its type, such as door. |
| `selection[].entity.name` | text or null | Its name, if it has one. |
| `selection[].entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `selected_count` | a whole number of at least 0 | How many things are selected. |
| `has_moved` | true or false | Whether the camera moved. It can't move to something without a place. |
| `position` | a list of 3 items (each: a number) | Where the camera is now. |
| `facing` | a number | Where it looks, in degrees. |
| `pitch` | a number | How far up it looks, in degrees. |

## show-licenses

Shows the licenses of this program and of everything it contains. The text is long.

Read-only.

Input: an empty object.

| Result | Value | Description |
| --- | --- | --- |
| `text` | text | Each license text, after the names of what it belongs to. |

## show-view

Shows what the person sees in the window of the editor at this moment. Call it first whenever they say here, there, this, that wall or what I'm looking at, and again when they may have moved. Returns a picture of the 3D view, where the camera is, and what is selected, in the middle of the picture and under the mouse pointer, each with its line in the map. What they mean is most likely what is selected, or else in the middle: the pointer often moves away while they write. Change the lines with edit-map and the revision. Works only while the person lets agents connect in the window.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `with_2d_views` | true or false | `false` | Shows the 2D views in the picture too: from above on the upper right, from the front on the lower left, and from the right on the lower right. If the person has them off, the picture has only the 3D view. |

| Result | Value | Description |
| --- | --- | --- |
| `folder` | text | The project's folder. |
| `map` | text | The open map. All lines are lines of it. |
| `revision` | text | The version of the map that the lines are from, for edit-map. |
| `position` | a list of 3 items (each: a number) | Where the camera is, as screenshot takes it. Without 2D views, the camera also shows what is behind the panels, so its middle is not that of the picture. |
| `facing` | a number | Where the camera looks, in degrees, as screenshot takes it. |
| `pitch` | a number | How far up the camera looks, in degrees, as screenshot takes it. |
| `selection` | a list (each: an object) | Everything that the person selected, at most the last 100 things. The one that they selected last is the last one. |
| `selection[].kind` | "shape" or "model" or "light" or "spawn" or "entity" | What it is. |
| `selection[].line` | a whole number of at least 0 or null | Its line in the map. |
| `selection[].text` | text or null | What that line says. |
| `selection[].entity` | an object or null | The entity that the shape or model belongs to, or that it is. |
| `selection[].entity.type` | text | Its type, such as door. |
| `selection[].entity.name` | text or null | Its name, if it has one. |
| `selection[].entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `selected_count` | a whole number of at least 0 | How many things are selected. |
| `middle` | an object or null | What is in the middle of the 3D view, unless that is the sky. |
| `middle.kind` | "shape" or "model" or "light" or "spawn" or "entity" | What it is. |
| `middle.line` | a whole number of at least 0 or null | Its line in the map. |
| `middle.text` | text or null | What that line says. |
| `middle.entity` | an object or null | The entity that the shape or model belongs to, or that it is. |
| `middle.entity.type` | text | Its type, such as door. |
| `middle.entity.name` | text or null | Its name, if it has one. |
| `middle.entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `middle.point` | a list of 3 items (each: a number) | Where the line of sight meets it, in metres. The surface of water does not count. |
| `middle.distance` | a number | How far that is from the camera, in metres. |
| `middle.side` | text or null | The side of the shape there, such as +x, if the map can name it. |
| `middle.texture` | text or null | The texture there. A model has none that the map knows. |
| `pointer` | an object or null | What is under the mouse pointer in the 3D view. Nothing if the pointer is elsewhere, or hidden because the mouse turns the camera. |
| `pointer.kind` | "shape" or "model" or "light" or "spawn" or "entity" | What it is. |
| `pointer.line` | a whole number of at least 0 or null | Its line in the map. |
| `pointer.text` | text or null | What that line says. |
| `pointer.entity` | an object or null | The entity that the shape or model belongs to, or that it is. |
| `pointer.entity.type` | text | Its type, such as door. |
| `pointer.entity.name` | text or null | Its name, if it has one. |
| `pointer.entity.line` | a whole number of at least 0 or null | Its line in the map. |
| `pointer.point` | a list of 3 items (each: a number) | Where the line of sight meets it, in metres. The surface of water does not count. |
| `pointer.distance` | a number | How far that is from the camera, in metres. |
| `pointer.side` | text or null | The side of the shape there, such as +x, if the map can name it. |
| `pointer.texture` | text or null | The texture there. A model has none that the map knows. |
| `is_newest` | true or false | Whether the picture shows the newest version of the map. If not, look again in a moment. |
| `is_light_final` | true or false | Whether the picture has the final light, and not a coarse preview of it. |
| `state` | text | What the window is doing, as it tells the person. |
| `problem` | text or null | Why the window can't show the newest version, if it can't. |
| `has_2d_views` | true or false | Whether the person has the 2D views on. |

## try-menu

Presses buttons in the menus of a project without a window, as a player would, and says what each one asks the game to do, which menus are open then and what can be pressed there. Says which map a button such as Play starts, and fails if that map can't be read. Nothing is really played, saved or joined.

Read-only.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `menu` | text or null | `null` | The menu to begin with: main is the file menus/main.toml. The start_menu of isotope.toml unless given. |
| `playing` | true or false or null | `null` | Whether a game runs behind the menu. Unless given, only if isotope.toml names it as a pause_menu. |
| `press` | a list of at most 100 items (each: text) | `[]` | The texts of the buttons to press, in this order, as the player reads them, also the answers to questions. Of two with the same text, the first is pressed. Escape presses that key, which goes back or opens the pause menu. |

| Result | Value | Description |
| --- | --- | --- |
| `first` | an object | Before anything was pressed. |
| `first.playing` | true or false | Whether a game runs. |
| `first.menus` | a list (each: text) | The names of the open menus. The last one is on the screen. |
| `first.buttons` | a list (each: text) | The texts of the buttons that can be pressed now, and the names of example saved games. While there is a question, only its answers. |
| `pressed` | a list (each: an object) | What each press did, in their order. |
| `pressed[].button` | text | What was pressed. |
| `pressed[].requests` | a list (each: text) | What the game was asked to do, as menus write it, such as play or open options. Empty if the button asks a question first. |
| `pressed[].starts` | text or null | The map that starts. |
| `pressed[].then` | an object | What is on the screen after that. |
| `pressed[].then.playing` | true or false | Whether a game runs. |
| `pressed[].then.menus` | a list (each: text) | The names of the open menus. The last one is on the screen. |
| `pressed[].then.buttons` | a list (each: text) | The texts of the buttons that can be pressed now, and the names of example saved games. While there is a question, only its answers. |

## undo-file

Takes back the last change that write-file, edit-file or delete-file made to a file, also one from before the program was started. Can be repeated.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `file` | text | required | The file, such as menus/main.toml. |

| Result | Value | Description |
| --- | --- | --- |
| `file` | text | The file. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |
| `warnings` | a list (each: an object) | Parts that don't work yet, such as names of files that are still missing: all in this file, and what the change broke in others. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## undo-map

Takes back the last edit-map, change-things or place-group of a map, also one from before the program was started. Can be repeated.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `map` | text | required | The map, such as maps/start.map. |

| Result | Value | Description |
| --- | --- | --- |
| `map` | text | The map. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |

## write-definitions

Writes a file into a project that tells code editors which functions scripts can call. Replaces the one from before, which nobody has to edit. docs/scripts.md explains how code editors use it.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |

| Result | Value | Description |
| --- | --- | --- |
| `files` | a list (each: text) | One for each scripting language that has such files. |

## write-file

Adds one of the files that list-files can list, or replaces all lines of one. Refuses what the game could not read, and says why. A name of something that the project doesn't have yet is only a warning, so files can be made in any order. undo-file takes a replacement back.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `file` | text | required | The file, such as menus/main.toml, controls/usual.toml, texts/german.toml, settings.toml or isotope.toml, or one in scripts, item-scripts or view-scripts. |
| `lines` | a list (each: text) | required | All its lines. |
| `revision` | text or null | `null` | The version to replace, as read-file or the last change gave it. Refused if the file has changed since. Leave it out for a new file. |

| Result | Value | Description |
| --- | --- | --- |
| `file` | text | The file. |
| `revision` | text | Names the version that it has now, for the next change. |
| `line_count` | a whole number of at least 0 | How many lines it has now. |
| `can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `can_redo` | a whole number of at least 0 | How many changes can be made again. |
| `warnings` | a list (each: an object) | Parts that don't work yet, such as names of files that are still missing: all in this file, and what the change broke in others. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |

## write-files

Does what write-file does for several files at once: adds new ones and replaces all lines of others. Checks all of them first, and writes either all or none. undo-file takes each replacement back.

Changes the project.

| Input | Value | Default | Description |
| --- | --- | --- | --- |
| `folder` | text | required | Name of the project's folder. |
| `files` | a list from 1 to 50 items (each: an object) | required | The files, each of them once. |
| `files[].file` | text | required | The file, as write-file takes it, such as menus/main.toml. |
| `files[].lines` | a list (each: text) | required | All its lines. |
| `files[].revision` | text or null | `null` | The version to replace, as read-file or the last change gave it. Refused if the file has changed since. Leave it out for a new file. |

| Result | Value | Description |
| --- | --- | --- |
| `files` | a list (each: an object) | The files, in the order of the input. |
| `files[].file` | text | The file. |
| `files[].revision` | text | Names the version that it has now, for the next change. |
| `files[].line_count` | a whole number of at least 0 | How many lines it has now. |
| `files[].can_undo` | a whole number of at least 0 | How many changes can be taken back. |
| `files[].can_redo` | a whole number of at least 0 | How many changes can be made again. |
| `warnings` | a list (each: an object) | Parts that don't work yet, such as names of files that are still missing: all in these files, and what the change broke in others. At most 20. |
| `warnings[].file` | text | The map, a script, or another file such as a material. |
| `warnings[].line` | a whole number of at least 0 or null | Line in the file, if it is known. |
| `warnings[].message` | text | What is wrong. |
| `warnings[].fix` | text or null | What to do about it, if that is known. |
