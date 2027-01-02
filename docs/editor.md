# The window of the editor

    isotope-editor --edit my-game

This opens the project in the folder `my-game` and shows its start map in 3D. Without a name after `--edit`, the window first lists your projects, to open one or make another. Add `--workspace FOLDER` before it if you are not in the folder that holds your projects. In this repository, try:

    cargo run --release -p isotope_editor -- --workspace examples --edit showcase

![The window with a crate that is selected, and the 2D views](screenshots/editor.png)

The window follows the file of the map. Whoever changes it, a coding agent, a [command](commands.md#change-a-map) or you in a text editor, the change appears by itself: first in a coarse light, then as the game shows it. If the map has a mistake, the window names the file and the line, and keeps showing the last version that worked.

The [menu bar](#menus) at the top has everything that isn't in a panel or a tool. Beside it is what people do often, and the [ribbon](#the-ribbon) below has all tools.

| To | Do this |
|---|---|
| Look around | Hold the right mouse button and move the mouse |
| Fly, also through walls | Meanwhile, press W A S D, E for up and Q for down. Shift is faster. |
| See what changed | **View**, **Look at the change** moves the camera to the first shape or model that the last change added or replaced |
| [Try out the map](#try-out-the-map) | **Play: 1 player** at the top right, **Play**, **Play here**, or F5 |
| Take a change back | **Edit**, **Undo**, or Ctrl+Z. It takes back what `edit-map` and `change-things` did, also if an agent used it. |
| Make it again | **Edit**, **Redo**, Ctrl+Y or Ctrl+Shift+Z |
| Use shortcuts on another keyboard | They go by the letter on the key. The keys to fly go by their position, so that they are next to each other on every keyboard. |
| Connect a coding agent | Click **Agents**, **Connect Claude Code**, once for all projects. For others, use **Copy settings for other agents**. [More about this](agents.md#connect-it-once) |
| Let agents work on this project | Tick **Agents**, **Let agents connect**. The editor remembers it for each project, and the top right of the window says who is connected. |
| Show an agent what you mean | Fly there or select it, then say "this wall" or "here". The agent can [see the same view](agents.md#show-an-agent-what-you-mean). |
| See what an agent shows you | Its yellow outlines and the yellow line at the bottom go when you click or press a key. To stop agents from selecting things and moving the view, untick **Agents**, **Let agents select and move the view**. [More about this](agents.md#let-an-agent-show-you-something) |
| Allow or refuse a command of an agent that can't be undone | Click **Allow** or **Refuse** in [the question](agents.md#allow-or-refuse-a-command) near the bottom of the window. Without an answer, it is refused. |
| Open another map | Click it in the list, or under **File**, **Open map** |
| Open another project | Click it under **File**, **Open project**, which lists those in the same workspace |
| Make a project | Open **File**, **New project**, write a name for its folder and who makes it, and click **Create**. It then opens. Its license is "All rights reserved" until you [change it](projects.md#project-settings). |
| Look at an entity, a model, a light or a player start | Double click it [in the list](#find-something-in-the-list), or select it and press F |

## Menus

- **File** opens and makes projects, and opens maps.
- **Edit** has **Undo** and **Redo**.
- **View** has the [panels](#arrange-the-panels), the [2D views](#2d-views), **Reset layout** and **Look at the change**.
- **Play** starts the game, and has the [choices for that](#with-several-players-or-a-bad-connection).
- **Agents** connects coding agents with the editor, lets them into the open project, and lets them select things and move the view.
- **Help** lists the most important controls, and opens the folder with the [crash reports](commands.md#logs-and-crash-reports).

Modules can add entries to these menus, and menus of their own. The keys that do the same as an entry are at its right. What can't be used now is gray. Point at an entry to read what it does, or why it can't be used.

You can also use the menus with the keyboard alone:

| To | Press |
|---|---|
| Open **File**, or close the menu that is open | Alt or F10 |
| Go to the next or the previous menu | Right or Left |
| Go to another entry | Down or Up. An entry with an arrow opens its own menu: Right goes into that, and Left back. |
| Go to the next text field or button of **New project** | Tab |
| Choose the entry | Enter |
| Close the menu | Escape |

While a menu is open, it has all keys: tools, shortcuts and the camera get none. If you start to look around, the menu closes. No tool gets the click that closes a menu.

## The ribbon

It has a button for each tool at the left. Click one, and the ribbon opens beside the tools with everything that the tool offers, in groups whose titles say what they are for. Click the tool again to put it away. The one that is chosen is blue. Tools of [modules](#panels-menu-entries-and-tools-of-modules) are there too.

![The ribbon with the tool Box, about to make an arch](screenshots/editor-shapes.png)

| Tool | Groups |
|---|---|
| **Select** | **Drag to** chooses what the [handles](#move-turn-and-scale-with-handles) do. **Steps** says how far things turn and move at once. **Selected** names what is selected and has what you can do with it, such as **Copy**, **Left 15°** and **Hollow**. |
| **Box** | **Shape**, **Texture**, and the **Grid** that corners go to |
| **Cut**, **Corners** | **Grid**, and for **Cut** also which part to **Keep** |
| **Paint** | **Texture**, whether to paint the **Whole shape**, and the size and shift on the **Selected** side |
| **Place**, **Model** | **What to place**, and for models also how they turn, their size, and what players bump into |

A button with a small arrow opens a list. What can't be used now is gray, and says why when you point at it.

What people do often without a tool is in the row above, beside the menus: **Undo**, **Redo**, **Play here**, and what the views show. What is switched on there is light gray.

In a narrow window, texts go first: point at an icon to read its name. If that isn't enough, the last tools move into a menu behind the button with three dots, and the last buttons beside the menus go, because the menus have them too. If a tool offers more than fits, turn the mouse wheel over it to see the rest.

## While the light is calculated

The final light of a large map takes a while. You can go on working meanwhile, and a new change starts it again.

- If only lamps changed, and the map has no [lights that switch](maps.md#lamps) or doors with the word `shadow`, you see them in their new place in less than a second in a map of the size of `examples/showcase`. Until the final light is ready, two things stay as they were: the light that other surfaces reflect, and the light on whatever moves.
- After any other change, a coarse light comes first.
- The bottom of the window says how much of the final light is done. **Stop** ends the work, and the window then says that the light is not final. The next change starts it again, and so does opening the project again.
- With the final light, **Warnings** at the bottom also lists shapes that flicker because their faces are in the same place. Click one to move the camera there. [`compile-map`](commands.md) lists the same ones, and says if the map is open to the outside.

## Try out the map

Press F5, or click the button at the top right, which starts with **Play**. The game opens in a window of its own, on the open map and where the camera is. If the camera is closer to the floor than the eyes of a player, you stand on that floor. If there is no room, such as in a wall or outside, you appear at a player start.

- Escape frees the mouse, and pressing it again closes the game. You can also close its window. Playing never changes the file of the map.
- The editor stays open meanwhile, and you or an agent can go on working there. A game that runs keeps the map it started with. Only one test runs at a time, and it closes with the editor, even if the editor crashes.
- While a game runs, whatever moves by itself in the editor stands still, such as water and animated models, so that the game gets the graphics card for itself. It goes on once the game ends.
- If the game ends with an error, the bottom of the editor says why. A crash of the game can't take the editor with it, because the game is a program of its own.
- It has the same parts and settings as the finished game. On Linux, you may have to [install a program](#hear-sounds-on-linux) to hear it.
- It starts in about a second if this computer has kept the light of the map. The editor calculates that whenever the map changes, so wait until the bottom of the window says "Ready".

Coding agents use [`run-game`](commands.md), which starts anywhere with `--start`.

### With several players or a bad connection

The menu **Play** says how the next game starts, and the button at the top right shows the choice. It stays until you close the editor.

- **Players:** up to 4. Each gets a window. The first one is larger, and starts where the camera is; the others start at the player starts of the map. Click into a window to play in it. The others go on meanwhile.
- **Delay:** how long packets take to the server and back, as if it was far away. Every player has it.
- **Packets lost:** the share that never arrives, in each direction.

Closing the first window ends the test for everyone. Closing another one only takes that player out of the game. If the game of another player failed, the editor says so at the end of the test.

A map needs a free player start for each player. Otherwise some appear inside each other, and see little until they walk apart.

Only programs on this computer can reach the server of the test. Its packets are not encrypted.

## Find something in the list

The panel **Entities** lists all entities, models, lights, player starts and paths, and the light of the world. **Models** has those that belong to the world, with their lines. Those of an entity are below it, with its shapes. Each type has a section with its icon and how many there are. The icons have the colors of the [marks](#invisible-things) in the 3D view, and that of a light has the color of its light.

| To | Do this |
|---|---|
| Find something | Write part of its name or its type in the field at the top. Escape shows everything again. |
| See its properties | Click it. Another click puts it away. |
| Move the camera to it | Double click it. For what is selected, also in a view, click the button with the frame or press F. |
| See the shapes and models of an entity | Click the arrow before its name. A click on a shape or model selects that one. |
| Close a section | Click its title. It stays closed while the project is open, until you select something in it elsewhere, such as with its mark. |
| See what starts what | Click the button **By links**, the second beside the search. The button before it brings the sections back. |

- An entity without a name is "unnamed", with a number.
- "no place" means that the map says nowhere where the entity is, such as for a `relay`. The camera can't move to it, and no view shows it.
- A red triangle marks an entity with a [problem](#problems-of-entities), and a model whose file is missing or broken. Point at it to read what is wrong.
- By links, each entity has those under it that it names, such as a button its door. Something that several name is under each of them, but only the first one is open. If links go around in a circle, the circle ends with "loops back". What has no links comes last.

## Change an entity

Select something in the list, by its [mark](#invisible-things), in a [2D view](#2d-views) or with **Select**. The panel **Properties** then shows a table of everything that you can choose for it. This works for entities, also of types from the scripts of the project, and for whatever else is a line of the map: shapes, models, water, ladders, forces, lights, player starts, [paths](#draw-a-path) and the [light of the world](#change-the-light). Above the table is what it is, with its line in the map.

Point at a name to read what it means, what it can be and what happens if you leave it out. Gray values are not in the map, so the default counts. Some say in words what happens then, such as "made from color". Click a title such as **Look** to close or open its rows.

| To | Do this |
|---|---|
| Write a number, a text or a place | Click the field, write, and press Enter or click elsewhere. Escape leaves it as it was. Tab goes to the next one. |
| Change a number in steps | Click it, and press Up or Down or turn the mouse wheel. Shift makes the steps ten times as large, and Ctrl a tenth. |
| Change a number with the mouse | Drag its name, or the X, Y or Z in front of it, to the left or right |
| Switch something on or off | Tick it |
| Choose from a list, a color, a [texture](#choose-a-texture-by-its-picture) or a [model](#choose-a-model-by-its-picture) | Click it. Lists of entities have only names that would work, and those that are linked already. |
| Choose something where the row only says what happens | Click that text |
| Go back to the default | Click the arrow at the end of the row, or write the default. The value then disappears from the map. |
| Go from a shape to its entity | Click the button after "Part of" |
| Give a shape to an entity, or back to the world | Choose the name beside `entity`, or **None** |
| Change a side that has a texture of its own | Open **Sides**, at the end |

Each change is one [`edit-map`](commands.md#change-a-map), so **Undo** takes it back. Only that line changes, and its order, spacing and comment stay. If something can't be written, the panel says why below it, and the map stays as it is. For example, an entity with shapes can't get another name, because its shapes would lose it.

What you wrote without pressing Enter counts too, when you select or drag something, close the panel or the window, or start the game.

Coding agents can change the map meanwhile. Your change is then made on top of theirs. If they changed the same value, or the line is gone, the window tells you instead of writing anything.

The row **Script** has a button with the name of the [script](scripts.md) that defines the type. Click it to open the script in a [tab](#change-menus-controls-and-other-files) beside the 3D view. A type such as a door is built into the program and has no script.

A script that you save or add counts at once. You don't have to open the project again to use its types.

### Change the values of several things

Select [several things](#change-several-things-together) with **Select** and Shift. **Properties** says how many there are and of which kinds, and shows the values that all of them have. Where they don't agree, the field says "several", or "..." for one of three numbers. A change goes to all of them, in one step to undo. If you write only one of three numbers, such as Z, everything keeps its own X and Y.

## Change the light

Choose **Select** and click the mark of a [light](#move-lights-player-starts-and-entities). **Properties** then shows [its values](#change-an-entity). The sun, the sky and the ambient light have no place in the map, so they are at the end of the panel **Entities**, under **Light of the world**. A gray line with a + adds the one that is missing.

| To | Do this |
|---|---|
| Choose a color | Click the color, and then click or drag in the field that opens, or write its red, green and blue |
| Make its shadows softer | Give it a larger `size`: the radius of the shining ball |
| Make a spotlight | Choose **spotlight** beside `shines`. It shines on what is below at first. `toward` is the place that it points to, and `cone` how wide it shines. **all directions** removes both. |
| Add the sun, the sky or ambient light | Click its gray row, which begins with **+** |
| Turn the sun | `compass` is where it stands: 0 is north, which is +Y, and 90 is east. `height` goes from 0 at the horizon to 90 straight above. The sky must be open for it. |
| Change what players see of the sky | Click the text beside `top` or `horizon` to choose that color, and the one beside `texture` to [choose a picture](#choose-a-texture-by-its-picture) that goes [around the horizon](maps.md#sky). The arrows at the end take them away. |
| Take one of these three away | Select it and click **Remove** |

The selected light also shows where it shines, in its own color, in the 3D view and in the [2D views](#2d-views), with or without a tool:

- A circle around a lamp is its `radius`, where its light ends. The 3D view has three of them, which together look like a ball.
- A spotlight has a line to the place that it points to, with a square handle there, and four lines and a ring around its cone. The ring is as far away as the handle, or where the light ends if that is closer.
- An arrow at the mark of the sun shows the way of its light.

To turn a spotlight, choose **Select** and drag its handle. In the 3D view, it goes along the surface under the pointer, such as a wall. In a 2D view, it stays as high or deep as it was. It goes to the grid that you choose with **Move by**, but always exactly on the surface. The light follows, and the map changes once you let go, in one step to undo. If the handle is under the mark of its light, such as in the view from above while it shines straight down, use another view: there, you move the light. The handle can only be dragged while nothing else is selected. [Small squares](#small-squares-for-single-values) change how far and how wide it shines.

While you write a value, turn the wheel or drag, the 3D view already shows the new light, a little coarser if it is that of the sun or the sky. The map changes once you let go: one step to undo, which touches only the line of that light. [The map format](maps.md#light) explains the values.

The 3D view also shows each [`moving_light`](maps.md#lights-that-move) that is on at first, and its new values while you change them. It goes along when you move its carrier with the slider **Ride**.

## Arrange the panels

At first, **Maps** and **Entities** are left of the map, and **Properties** has the whole height at its right. Other panels, such as **Assets**, open in tabs beside **Entities**. The map stays in the middle. Everything around it can move, also the panels that modules add.

| To | Do this |
|---|---|
| Move a panel | Drag its tab. A coloured area shows where it will go. Press Escape to leave it where it was. |
| Put it beside the map | Drop it on the map, close to the side that you want |
| Give it a whole side of the window | Drop it at the very edge of the window |
| Put it into tabs with another | Drop it in the middle of the other panel, or on its tab. Close to an edge of the other panel, it goes beside it. |
| Move all tabs of a place at once | Drag the empty part next to them |
| Resize | Drag the line between two parts. A double click makes both equal. |
| Close or open one | Click the cross in its tab, or tick it under **View**. It opens again where it was. |
| Start again | **View**, **Reset layout** |

The editor keeps the arrangement for each project, whether the [2D views](#2d-views) are on, and which [marks](#invisible-things) are hidden, in the folder `.isotope`, which does not go into Git. If that file is damaged, you get the arrangement from the start.

## Invisible things

The 3D view shows a mark for everything in the map that players never see, also through walls. Marks that are far away are smaller and fainter, and at last only dots. Point at one to read its name. A shape that the map calls [`unseen`](maps.md#statements) has thin light blue edges instead of a mark; click between them to select it.

| Mark | What it is |
|---|---|
| A bulb, in the colour of its light | A light |
| A cone, in the colour of its light | A spotlight, and where it shines |
| A sun with an arrow | The sun, and where its light goes. It has no place, so it hangs 4 metres from the first player start, where someone there sees it in the sky. |
| A green person with an arrow | A player start, and where they look |
| A purple speaker | An entity that makes a sound |
| A blue box | An area, such as that of a `trigger` |
| A turquoise box with an arrow | A `ladder`, and where someone looks who climbs it |
| A lime box with three lines and an arrow | A `force`. Its name says what it does: a jump pad if it throws, else wind if it pushes, a conveyor if it carries, or only other gravity. The arrow shows where that moves things, and other gravity has none. |
| A red frame with a cross | A [model](maps.md#models) whose file is missing or broken, so that nothing else shows it. All other models have no mark: click the model itself. |
| A pink line with arrows | A [path](maps.md#paths), with its round bends and where it leads |
| A blue square | Any other entity that has a place but no shapes |

- Click a mark, or the outline of a blue, turquoise or lime box, to select it. If several are there, another click selects the next one. While a [tool](#build-with-the-mouse) is chosen, the tool gets the click instead.
- **View**, **Invisible things** hides all marks, to see the map as players do, or only one kind. The 2D views still show them. The editor keeps that for each project.
- An entity without a place, such as a `relay`, has no mark. The list of entities says "no place" beside its name.
- New types of modules and scripts get their marks from their properties: `origin` or `at` is a place, `min` and `max` are an area, and a text called `sound` or `track` makes it a sound.

The game and the command `screenshot` never show marks.

## 2D views

Tick **View**, **2D views** to see the map from three more sides next to the 3D view: from above, from the front and from the right. They show the outlines of all shapes and models, also of those behind others. The outline of a model is that of what players bump into, or of the box around it with `solid none`.

| To | Do this |
|---|---|
| Move a view | Drag it |
| Zoom | Turn the mouse wheel. What is under the pointer stays there. |
| Select an entity | Click one of its shapes or models, or its mark, as in the list. If several are there, the smallest comes first, and another click selects the next one. |

| Colour | What it is |
|---|---|
| Gray | Shapes and models of the world, and water |
| Blue | Shapes and models of entities, and the areas of triggers. An entity without shapes has a square with its name, if it has a place: the property `origin` or `at`, or `min` and `max`. |
| Orange | The selected entity |
| Green | Where players start, and where they look |
| Purple | Entities that make a sound |
| Turquoise | Ladders |
| Lime | Forces, such as wind, conveyors and jump pads |
| Red | A model whose file is missing or broken, with its name |
| The colour of its light | A light |
| Pink | The camera of the 3D view, and where it looks |

The name of each view also says how far apart the lines of its grid are. Every tenth line is brighter, and the lines through 0 are the brightest.

A thin blue arrow leads from each entity to those that it names, such as from a button to its door. The arrows of the selected entity, from it and to it, are orange, and also in the 3D view. An entity without a place, such as a `relay`, has none.

## Place entities, lights and player starts

1. Click **Place** in the [ribbon](#the-ribbon), and then the button under **What to place**, which says what that is. Choose something else from the list; the field above it searches names and descriptions.
2. Click on a surface in the 3D view, or anywhere in a 2D view. White lines show where it will go.
3. Click **Place** again to put the tool away.

- The list has lights, player starts, all types of entities that need no shapes, also those of modules and of the project's scripts, and [saved groups](#use-something-again). A new script appears there as soon as its file is saved.
- Everything goes to a grid of 0.25 metres. On a surface, only the directions along it do.
- A 2D view does not show how high or how deep something is. So it gets that from the last place, and at first from the first player start. From above, a light hangs 2 metres higher than that.
- An entity gets a name that is still free, such as `trigger-1`. One with an area, such as a `trigger`, gets 1 metre in each direction.
- A type without a place, such as `relay`, `stop` or `music`, is only added to the map and the list of entities, wherever you click.
- Each click adds one line to the map, after the last shape, entity or player start. Undo takes it back. If a player has no room at a new start, the bottom of the window says so, and nothing changes.

## Place models

1. Save a [Blender file or a .glb](models.md#from-blender) in the folder `models` of the project.
2. Click **Model** in the [ribbon](#the-ribbon), and choose the model beside the tools. The choice stays until you close the window.
3. Click on a surface in the 3D view, or anywhere in a 2D view. White lines show the box around the model before you click, with a line on its ground that leads to its front.
4. Click again for another one, or click **Model** again to put the tool away.

You can also drag a model from a panel into a view and let go where it goes. The same lines show where that is, and **Turn**, **Scale** and **Solid** count too. The tool that you have chosen stays chosen. Let go over a panel or press Escape to place nothing. If a model can't be placed there, the bottom of the window says why.

- **On a floor or on another model**, its lowest point stands on the surface. **At a wall**, it touches the wall from outside, as high as you click. **At a ceiling**, it hangs below.
- Its origin goes to a grid of 0.25 metres along the surface.
- A 2D view puts it as high or as deep as the last one, and at first where the first player start is.
- **Turned to** is how far it is turned to the left, seen from above. **Left** and **Right** change that by the step that you choose with **Turn by**. **Scale** makes it larger or smaller, and **Solid** is [what players bump into](maps.md#models). All of this counts for the next ones that you place.
- Each click adds one line to the map, such as `model chair  at 2 1 0  turn 90`. Undo takes it back. Coding agents add the same line with [`edit-map`](commands.md#change-a-map).

## Move, turn and scale with handles

Choose **Select** and click something: a shape, a model, water, a ladder, a force, a light, a player start or an entity. Colored handles appear at its middle, in every view. Red goes along X, green along Y and blue along Z. They also work for [several things](#change-several-things-together) at once, around the middle of all of them.

| To | Do this |
|---|---|
| Move it | Press W, or click **Move** in the ribbon. Drag an arrow, or a square to move along two axes. |
| Turn it | Press E, or click **Turn**. Drag a ring. |
| Make it larger or smaller | Press R, or click **Scale**. Drag a cube, or the one in the middle for all directions at once. |
| Hide them | Press Q, or click the blue one again. Do this if they are in front of a small thing. You can still drag the thing itself, its edges and its [small squares](#small-squares-for-single-values). |
| Go along the axes of a turned shape | Press X, or tick **Own axes**. Scaling always goes along them. |
| Choose the steps | Choose another size under **Move by**, or another angle under **Turn by**. A single box, water, ladder or force gets a size that fits the grid. Everything else gets larger by tenths. |
| Go without steps | Hold Shift while you drag |
| Cancel a drag | Press Escape before you let go |
| Hide the label | Untick **Show size** |

- Orange lines show the result while you drag, and a label says how far, by which angle or how large. The map changes once you let go, in one step to undo. If someone else changed the thing meanwhile, nothing changes.
- Without a drag, the label says what is selected, how large it is and on which line of the map.
- Only handles that work are shown. A lamp looks the same from all sides, so it can't be turned, and areas, water, ladders and forces turn only by 90 degrees. The bottom of the window says why.
- Turning a spotlight also turns the place that it shines at. Scaling a light changes its radius.
- A handle comes before everything behind it. A click on it, without a drag, still selects what is there.
- The letters don't change the handles while you write or fly.

### Small squares for single values

While only one thing is selected, small orange squares change some of its values:

| Square | What it changes |
|---|---|
| On the circle around a light | `radius`: how far it shines |
| On the ring at the end of a spotlight | `cone`: how wide it is |
| At the end of a line from a player start, a ladder or an entity | `facing`, or another direction of the entity. It turns by the angle of **Turn by**. |
| At the end of the way of a door, a lift or anything else that goes somewhere | `move`, or what its type calls the way. Orange lines show the shapes there, or a cross if it has none. |
| At the corners of an area, such as that of a `trigger` | `min` and `max` |

- They go by the steps of **Move by**, a cone by 5 degrees. Shift, Escape and undo work as above, and the label shows the new value.
- In the 3D view, a way that follows one axis stays on it. Use a 2D view to give it another direction. A corner goes along the ground if you look down, and otherwise upright.
- An arrow, a ring or a cube comes first if it is in front of a square. Press Q to hide them, or zoom in.
- A view doesn't show a square that would lie on the thing itself, such as from above on a door that goes straight up. A way of 0 without shapes has none either: write it in **Properties**.
- Types of modules and scripts get these squares from the meaning of their properties: `way` and `facing`.

### All shapes of an entity

A click on a door selects one of its shapes. Click it again, or click **More**, **Whole entity**, or choose the entity in the list, and all of its shapes are selected. They then move, turn, scale, copy and disappear together. The next click selects what is behind it.

## Move lights, player starts and entities

Choose **Select** in the ribbon. Then use the [marks](#invisible-things).

| To | Do this |
|---|---|
| Select one | Click its mark. Marks come before shapes, and another click selects what is under it. |
| Move it | Drag its mark. It moves by whole steps of the grid that you choose with **Move by**. |
| Copy it | Select it and click **Copy**. The copy is placed next to it, towards +X, and is selected. |
| Turn a player start | Select it and click **Left** or **Right**. For an exact angle, click **More** and drag **Turned to**, or click it to write one. 0 looks towards +X, and 90 towards +Y. |
| Make water, a ladder or a force of a box | Select it and click **More**, **Make water**, **Make ladder** or **Make force**: see [below](#water-ladders-and-forces) |
| Delete it | Select it and press Delete, or Backspace |

- In the 3D view, it moves along the ground. If you look almost straight ahead, it moves up, down and sideways instead.
- A selected entity is also selected in the list, so **Properties** shows it. The entity of a selected shape is selected there too, while **Properties** shows the shape.
- An area, such as that of a `trigger`, can be clicked at its mark in the middle or at its outline, and keeps its size.
- A spotlight that moves still shines at the same place, `toward`. If it is copied, or moved together with something else, that place moves too.
- The last player start can't be deleted, because nobody could join. The bottom of the window says so.

Each change is one step to undo, and leaves the comment and everything else in the line.

## Change several things together

Choose **Select**, click the first thing, and then hold Shift and click others: shapes, models, water, ladders, forces, lights, player starts and entities. Shift and a click on something that is selected takes it out again.

| To | Do this |
|---|---|
| Move all of them | Drag one of them, without Shift, or an arrow. |
| Turn or scale them together | Use the [handles](#move-turn-and-scale-with-handles) |
| Copy them | Click **Copy**. The copies are placed next to all of them, towards +X, and are selected. |
| Delete them | Press Delete, or Backspace |
| Select only one again | Click it without Shift |

- Each of these is one step to undo.
- A click with Shift takes what is in front. To reach what is under it, start with that one, by clicking until it is selected.
- **Properties** shows the values that [all of them have](#change-the-values-of-several-things).
- A copied entity gets a name that is still free. Links between the copies lead to the copies, and all others stay as they are.
- A shape of an entity, such as a door, is selected alone at first. Its copy belongs to the same entity. To get a second door, select the [whole entity](#all-shapes-of-an-entity) and copy that.
- If someone else changes one of the things while you drag, nothing moves.

## Use something again

A group is a part of a map in a file of its own, such as a table with a lamp, or a door with its button. You can place it in every map of the project.

1. Select what belongs to it. A shape of an entity brings the entity, but its other shapes only if they are selected too, or if the [whole entity](#all-shapes-of-an-entity) is.
2. Click **More**, write a name for the group and click **Save group**. This makes a file such as `groups/table.group`. If there is one with this name, it stays, and the bottom of the window says so.
3. Choose **Place**, and choose the group from the list. It is at the end, and the search finds all groups with `saved`.
4. Click where the middle of its lower side goes.

Entities get names that are still free, and links between them follow. Each placed group is one step to undo. Its lines then belong to the map, so changing the file of the group later doesn't change them. [The format of groups](maps.md#groups) explains the file. To replace or remove a group, delete its file.

## Problems of entities

**Problems** below the list of entities says how many there are. Click it to see what is wrong, such as a target that does not exist or can't be activated. These are the same warnings that `compile-map` gives, so at most the first 20. Click one to select its entity. The list then shows it, with a red triangle.

## If something else changes or stops

Undo refuses if the map was changed in another way since, such as in a text editor, so that this work is not lost.

If the editor or the computer stops suddenly, there is nothing to save or repair. The file of the map always holds a complete version, at worst without what was changed in the last seconds, and undo still works. The window opens again at the map and the place where you left it.

## Build with the mouse

Choose a tool in the [ribbon](#the-ribbon), and click it again to put it away. Point at a tool, or at any other button, to read what it does. While a tool is chosen, the bottom of the window says what to do next, how large a new box gets, and why a click did nothing. While one is chosen, it gets the left mouse button in all four views, so move the 2D views with the right or middle one. Whatever would change is orange. With **Paint**, that is what the numbers belong to, and a pale outline shows what a click would paint. Each change is one step to undo. It touches only the line of the shape, and adds lines if one shape becomes several.

| To | Do this |
|---|---|
| Make a box | Choose **Box** and drag from one corner to the other. In a 2D view, the box is as deep as the last one that you made or changed, and at the same place; the first goes from 0 to 1. In the 3D view, it stands on the surface where you start. |
| Make a ramp, a cylinder or an arch | The same, with another **Shape** in the ribbon. [More about it](#ramps-cylinders-and-arches) |
| Choose its texture | Click the picture above **Texture** and choose [another one](#choose-a-texture-by-its-picture) |
| Paint a side | Choose **Paint** and a texture, and click the side in the 3D view. In a 2D view, it is the one that faces you. With **Whole shape**, all sides get the texture. |
| Take over a texture | With **Paint**, hold Shift and click a side that has it |
| Line up a texture | With **Paint**, click the side, also with Shift to change nothing else about it. Then drag the numbers next to **Size** and **Shift**, or click them to write others. [They belong to this side](#line-up-a-texture), or with **Whole shape** to all of them. |
| Select a shape | Choose **Select** and click it. In a 2D view the smallest comes first, in the 3D view the nearest, and another click selects the next one. |
| Move it | Drag it by its middle. Something that you just selected this way can move at once. |
| Resize it | Select it first, and then drag an edge or a corner. If a [handle](#move-turn-and-scale-with-handles) is in front of it, use another place of the edge, or press Q. |
| Select a [model](maps.md#models) | Choose **Select** and click what you see of it. So a click between the legs of a chair selects what is behind it, and so does one on glass or on leaves with holes, unless the model has nothing else. In a 2D view, click anywhere in its outline. It has no edges to drag: drag it to move it along the ground, and use the [handles](#move-turn-and-scale-with-handles) for the rest. It gets larger or smaller only as a whole. |
| Select several | [Hold Shift](#change-several-things-together) and click them |
| Select all with the same texture | With **Paint**, click one, also with Shift to change nothing, and click **Select same**. Then choose **Select**. |
| Copy it | Select it and click **Copy**. The copy is placed next to it, towards +X, and is selected. If the shape belongs to an entity, so does the copy. |
| Turn it | Select it and click **Left** or **Right**, seen from above. Choose how far under **Turn by**: 90° keeps the shape on the grid. You can also drag a [ring](#move-turn-and-scale-with-handles), or click **More** and write an exact angle in **Turned to**. Resize the shape first, because the mouse can't do that while it has an angle. Go back to 0 for that. |
| Make a room of a box | Select it, choose how thick the walls get with **Move by**, and click **Hollow**. Six boxes replace it: a floor, a ceiling and four walls, inside the same outer sides. If the box is too small, the button is gray and says why when you point at it. |
| Make a door, a lift or a button of it | Click **Make entity**: see [below](#build-doors-lifts-and-buttons) |
| Cut a shape in two | Choose **Cut**, click the shape if it is not selected yet, and drag a line across it in a 2D view. [More about it](#cut-at-any-angle) |
| Slant a corner off | The same, with **Left** or **Right** above **Keep**: only the part at that side of the line stays |
| Move a corner or an edge | Choose **Corners**, click the shape if it is not selected yet, and drag one of the squares on its corners, or an edge. [More about it](#move-corners-and-edges) |
| Delete it | Select it and press Delete, or Backspace |
| Choose the grid | Click **Snap to**, or **Move by** with the tool **Select**, and choose a size. Sides go to its lines when you drag them. A shape moves by whole steps, so one that is off the grid stays as far off it. |

Sides of a `box`, `wedge` or `hull` can have [textures of their own](maps.md#textures-of-single-sides). Other shapes are always painted as a whole. **Select same** looks only at the texture of the whole shape, not at those of single sides.

All shapes can be moved. Those with `min` and `max` can also be resized, unless they have a `turn`, `pitch` or `roll`. For lights and player starts, see [above](#move-lights-player-starts-and-entities).

A change that would break the map is refused, such as taking away the floor under the only spawn. If someone else changes the map while you drag, both changes stay; if they changed the same shape, yours is dropped.

Turning by 90 degrees swaps the numbers of a shape where that gives the same shape. Its middle can then move by up to half a step, so that a shape on the grid stays there. Only something like a pillar with six sides gets a `turn`, and so can't be resized afterwards. Textures stay in line with the walls around them, and don't turn with a shape unless it has a `turn`.

Only boxes without `turn`, `pitch` or `roll` can become hollow. The parts keep the texture and the entity of the box, and `fit` stretches the texture over each part. A comment stays in the first line, and a copy has none.

### Ramps, cylinders and arches

Choose the **Shape**, and drag from one corner to the other as for a box. The shape fills that box, and orange lines show it meanwhile.

- A **Ramp** rises the way you drag, along its longer side. On a wall or in a view from the side, its slope goes from corner to corner as you drag.
- A **Cylinder** stands out from the surface where you start. It has 16 sides.
- An **Arch** lets players walk through along its shorter side, or into the wall if you draw it on one. In the map, its `min` is lower than what you see, because [the box of an arch](maps.md#curves-and-free-shapes) is that of the whole ring.

The choice stays until you close the window.

### Line up a texture

**Size** is in metres, and **Shift** counts in copies of the texture, across and down. The title below them says what they belong to:

- **side +x**, or another side: only the side that you clicked last, which is orange. They are its [`tile-on` and `shift-on`](maps.md#textures-of-single-sides) in the map. A side that has none shows the numbers of the shape, until you change them. **Same as shape** takes its own ones away again.
- **all sides**: the whole shape, so `tile` and `shift`. This is so while **Whole shape** is on, for shapes that can't have single sides, and until you click a side. Sides with a size or a shift of their own keep that. **Same on all sides** takes it away from all of them.

**Fit** always counts for the whole shape. It stretches the texture over each side exactly once, except those with a size of their own. The size of a side that fits is shown as **fits**: change it, and only this side no longer fits. For all sides, the size does nothing while **Fit** is on.

Painting changes nothing about size and shift, also with **Whole shape**. A number that you were still writing is dropped when you click another side or shape. A `tile-v` or `wrap` in the text stays as it is, but a side with a size of its own has the same size across and down.

### Cut at any angle

The cut goes along the line and straight into the view, through the whole shape, even if the line is shorter. While you drag, all views show the outline of the cut.

- Both ends of the line go to the grid. It cuts straight across, at the place where you started, until the mouse is half a step of the grid to one side. So a line that is not quite straight still cuts straight. The bottom of the window says which of the two it will be.
- **Keep** says what stays: **Both** parts, or only the one at the **Left** or the **Right** of the line, as seen from where you start it. The outline then shows only the part that stays.
- A box without `turn`, `pitch` or `roll` that is cut straight gives two boxes. Everything else gives a [`hull`](maps.md#curves-and-free-shapes) for each part, which can't be resized with the mouse and is no longer smooth.
- A sphere or an arch is several shapes, and gives a `hull` for each of them. If that makes more than 20, or if a part would have more than 32 corners, the bottom of the window says so and nothing changes. Then give the shape fewer `sides` first.
- The parts keep the texture and the entity. The new sides get the texture of the shape. A comment stays in the first line.
- Textures go on across the cut without a jump, and sides with their own texture keep it. There are exceptions, because a `hull` can't say everything: `fit` stretches the texture over each part anew, and round sides and those of a shape with a `turn`, `pitch` or `roll` can get theirs straightened.
- A cut that leaves an edge shorter than 5 mm is refused. Cut right through the corner, or further away from it.

### Move corners and edges

Every corner of the selected shape has a small square, in all views. The orange ones move, and all views show the new outline while you drag. Corners go to the grid. One that is off the grid stays so in a direction in which you move it by less than half a step.

- In a 2D view, several corners are often behind each other. They all move together, so dragging a corner of a box from above moves its whole edge, and dragging an edge moves a whole side.
- In the 3D view, only the corner or the edge under the pointer moves, along the ground. If you look almost straight ahead, it moves across your view instead, so also up and down.
- Shift and a click chooses more corners, or takes one back. Then drag one of them, and all move. A click on a single corner chooses only that, and a click beside the shape none.

A box stays a `box` while it can. Everything else becomes a [`hull`](maps.md#curves-and-free-shapes), which can't be resized with **Select** any more, but its corners can move again. The rest of the line stays, with these exceptions:

- A side with a [texture, size or shift of its own](maps.md#textures-of-single-sides) keeps them, and the line then calls it by where it looks now. If it is no longer flat, it breaks into two, and both get them. If nothing is left of it, they are gone.
- What was round or had a `turn`, `pitch` or `roll` changes as with a [cut](#cut-at-any-angle).

Drop a corner exactly on another one to make one of both. So a box becomes a wedge if you drag an upper corner onto the other one in a 2D view. Only undo takes them apart again.

No other corner ever gets lost. If one would end up inside the shape, on one of its sides or closer than 5 mm to another corner, the bottom of the window says so while you drag, the old outline stays, and letting go changes nothing. The same goes for a shape that would get flat. Spheres, most arches and shapes with more than 32 corners can't move theirs at all; give a cylinder 16 `sides` or fewer.

### Water, ladders and forces

The tool **Select** also moves, resizes, copies, turns and deletes [water](maps.md#water), [ladders](maps.md#ladders) and [forces](maps.md#wind-conveyors-jump-pads-and-gravity), alone or [together with other things](#change-several-things-together), and saves them in a [group](#use-something-again). There are two ways to make one: write its line in the map, or draw a box in its place, select it and click a button. Undo brings the box back.

- **More**, **Make water** keeps the texture of the box and its `tile`. What water can't have, such as textures of single sides, is left out. For `liquid`, `drag` and `current`, change the line in the map.
- **More**, **Make ladder** makes a place where players climb. Nobody sees it, so it has no texture, and the rails and rungs are boxes of their own. People climb it along its thinnest side, towards +X or +Y. The arrow of its [mark](#invisible-things) shows that. If it is the wrong way, click **Left 90°** twice.
- **More**, **Make force** makes a place that moves whatever is in it. It starts as a conveyor towards +X, with `carry 1.5 0 0`. In the panel **Properties**, `push` makes wind of it, `throw` a jump pad and `gravity` a place where things fall slower or faster. Nobody sees it, so build the belt or the pad from boxes.

In the 3D view, a click selects them in this order, and another click at the same place goes on to the next one:

1. The mark in the middle of a ladder or a force, and its outline, as with an area. Nothing of them can be clicked while its mark is hidden.
2. Shapes and the surface of water, the nearest first. So the bottom and what else is under water comes after the surface. The other sides of water can't be seen, so a click goes through them.
3. The space of a ladder or a force, after the wall behind it. Once it is selected, you can drag it from anywhere in this space.

In a 2D view, you can click them anywhere, and the smallest comes first, as with shapes. Use one to change how high or deep they are.

Turning also turns the `facing` of a ladder, the `current` of water, and the `push`, `throw` and `carry` of a force. Write the name of a door, lift or train at `entity` of a force in the panel **Properties**, and it [moves along](maps.md#forces-that-move); water and ladders never do. At `switch` of a force or water, choose [what turns it on and off](maps.md#switch-wind-conveyors-and-currents). Only boxes can become hollow or be cut. The buttons for that are gray and say why.

**Paint** gives water another texture when you click its surface, and **Size** changes its `tile`. To paint the bottom, fly below the surface.

## Draw a path

Rails, roads and tunnels follow a [path](maps.md#paths). Choose **Path** in the tool bar, and click one point after another. In the 3D view, click on a surface. The line goes to the pointer with its round bends, as the path will be.

| To | Do this |
|---|---|
| Finish the path | Press Enter, or double click the last point |
| Close it to a ring | Click the first point |
| Take the last point back | Press Escape or Backspace. After the first one, nothing is left of the path. |
| Lay something along it | Choose what in the row below the tool bar, such as **rails**, **road** or **tunnel**, with its width and its materials, and click **Lay**. Each click adds more, such as lamps to a road. |
| Lay something along another path | Choose its name in the same row |
| Lay something of your own | Save a path with what follows it as a [group](#use-something-again). It is then in the same list. [More about this](maps.md#your-own-sets-for-paths) |

If the path can't go to a point, such as because it would turn back too sharply, the bottom of the window says why, and the point isn't added.

**Select** changes a path. Click its line to select it, and then:

| To | Do this |
|---|---|
| Move a point | Drag its orange square, in any view. Or click the square, and drag one of its arrows, which also go up and down. |
| Make a bend wider or tighter | Drag the blue square in the middle of the bend |
| Add a point | Click the line between two others |
| Remove a point | Click its square, and press Delete. If too few would be left, the whole path goes. |
| Go back to the whole path | Press Escape |
| Move, turn, copy or delete all of it | As with a shape. What follows it comes along: copies have it too, and deleting a path deletes it. |

- A bend that doesn't fit stays as it was, and the label at the pointer says why.
- **Properties** shows the name of the path, whether it is closed, how long it is, and the place and radius of its points, or only of the one that you clicked. Without a radius, a bend is as large as fits.
- A new name also goes to everything that follows the path, and to trains and stops that name it.

Agents do the same with [`change-things`](commands.md#change-a-path).

### Let a train ride

1. Build the shapes of the train anywhere, with its long side along x or y, and select them with **Select**.
2. Click **Put on path** in the row below the tool bar, and choose the path. The shapes become a [train](maps.md#trains-on-paths), and go to the nearest place on it. They stand on its rails and look along it. An entity that is a train already only goes there. Shapes that can't be turned as they are, such as a box at a slanted place, become a `hull`, as when you turn them.
3. Drag the slider **Ride** in **Properties**. The train goes along the whole path in the 3D view, and its outline in the 2D views. It goes back when you let go, and the map doesn't change.

- The path is red where the train would go through something, and **Properties** and the warnings at the bottom say what and where. Its own rails don't count.
- A pink line across the path shows where trains stop. Place a `stop` near the path, give it the `path` in **Properties**, or select it and click **Put on path**. Arrows lead from trains and stops to their path.
- Doors, lifts and things that turn have the slider too.

## Build doors, lifts and buttons

1. Build the shapes, choose **Select** and click one. Hold Shift to select more.
2. Click **Make entity** and choose what they become. The list has all types that need shapes, also those of modules and of the project's scripts. Point at one to read what it does.
3. **Properties** now shows the new entity. For a button, click the button beside `target` and tick the door that it opens.

| To | Do this |
|---|---|
| Add shapes or models to an entity | Select one of its shapes, and the new ones with Shift. Then click **Make entity**, **Add to** and its name. |
| Take shapes out of their entity | Select them and click **Make entity**, **Back to the world** |

- The entity gets a name that is still free, such as `door-1`, and its line comes before that of its first shape.
- A door opens upwards by its own height. If the shapes are lower than 1 metre, such as those of a lift, `move` keeps the default of the type.
- Shapes that belong to another entity leave it. An entity that needs shapes and has none left is removed. If something still names it, [the list of problems](#problems-of-entities) says so.
- Each of these is one step to undo, and keeps the comments of the shapes.
- Lights and other things without shapes that are also selected stay as they are, and are then no longer selected.

## Choose a texture by its picture

With **Box** and **Paint**, the button next to **Texture** shows the picture and the name of the material that they use. Click it to open a list with every material and texture that a map of the project can use, also those of its packages and of the engine, sorted by name. **View**, **Assets** opens [a panel](#look-at-models-and-hear-sounds) that shows the same list and stays open.

- Write a part of the name into the field at the top to find one.
- Click a picture to use it with **Box** and **Paint**. The one in use is blue.
- Point at a picture, or at the button, to see it larger. Below it are the size of the picture, what is special about the material, such as see-through, moving or glowing, and the file that it comes from.
- A file that you add or change appears by itself.
- One that can't be shown has magenta and black squares, a red frame and the word "broken". Point at it to read what is wrong. If nothing has the name on the button, it is red and says "missing".
- To use a name before its file exists, write all of it into the field of the button's list and click **Use the name**.
- A material hides a texture with the same name, as in a map. The picture shows only its texture, without its glow or movement.

### Choose a model by its picture

The row `model` of a model in **Properties** has the same kind of button and list, with every model that a map of the project can use, also those in folders and packages. Each picture shows the model at rest, from the front and a bit from the side and above. Below the large one are its size in metres and how many triangles it has.

## Look at models and hear sounds

**View**, **Assets** opens a panel with the materials, models, sounds and music of the project, also those of its packages. Choose the kind at the top, and write a part of a name into the field to find something. A click on a material uses it with **Box** and **Paint**.

| To | Do this |
|---|---|
| Look at a model | Choose **Models** and click its picture. The tool **Model** then uses it too. |
| Turn it, or come closer | Drag the large picture, or turn the mouse wheel over it. |
| See an animation, or the boxes that shots can hit | Choose the animation below the picture, or tick **Hitboxes**. |
| Put a model into the map | Drag its small picture there. |
| Hear a sound or music | Choose **Sounds** or **Music** and click **Play**. It plays once, and ends when another one starts or the panel shows something else. |
| Find what could be removed | Choose **Unused**. |
| Find what is not there | Choose **Missing**. Below each file is what names it first, with the line. |

- **Limits:** below a model are its triangles, the width of its largest texture and its bones, each with the most that [its type](projects.md#model-types) may have. Anything above that is red. If Isotope made it lighter when it imported a Blender file, the panel says from what.
- **Too heavy:** a lighter copy is shown beside the model, and both turn together. **Save a lighter copy** writes it to a new file, such as `models/chair-light.glb`, as [`reduce-model`](models.md#heavy-models) does. The model stays as it is. If there can't be a copy, the panel says why.
- **Loudness:** the bars show how loud a sound is from its start to its end, and how far it has played. Music has only a line.
- **Unused:** what nothing in the project uses has a pale, slanted name in every list of the panel. Scripts that put names together are not noticed, so look before you delete something. What belongs to the engine is never marked. [`list-assets`](commands.md#find-unused-and-missing-files) tells agents the same.

### Hear sounds on Linux

On Linux, the editor plays sounds and music with another program: `pacat`, `pw-cat` from PipeWire 1.4 or later, or `aplay`. That is so for a map that you play from the editor, and for what you choose in the panel **Assets**. The library that the finished game uses is missing on servers, where the commands of the editor must work too. Most desktops have one of the programs. If the editor finds none, the panel says so, and a map goes on silently with a warning in the [log](commands.md#logs-and-crash-reports). Then install one:

    sudo apt-get install pulseaudio-utils          # Debian and Ubuntu, also with PipeWire

Its package is called `pulseaudio-utils` on Fedora, and `libpulse` on Arch Linux. Windows and macOS need nothing.

## Change menus, controls and other files

**View**, **Files** opens a panel with the texts of the project besides its maps, in folders: scripts, [item scripts and view scripts](scripts.md), [menus](menus.md), [controls](controls.md), materials, [surfaces](materials.md#surfaces-for-sounds-and-effects) and [translations](translations.md). Below them are **Project settings**, which is `isotope.toml`, and the [settings](settings.md) of the game. A click opens a file in a tab beside **3D view**. Beside each script stands how many entities of the open map use it.

| To | Do this |
|---|---|
| Find a file | Write a part of its name into the field at the top. It also finds files in closed folders. |
| See only what the open map needs | Click **Used by this map**. Those are the scripts of its entities and what these scripts name, and its menus, controls and materials. Names that a script puts together can't be found. [`list-files`](commands.md) with `--map` tells agents the same. |
| Make a file | Click **+ New file**, or click a folder with the right mouse button. Choose what it is for and write its name. It gets a short text that works, such as a script with one type of entity. |
| Rename, copy or delete one | Click it with the right mouse button. The editor asks before it deletes a file, and **Bring back** in the panel undoes that. |
| Change one | Click it and write |
| Save | Click **Save**, or press Ctrl+S |
| Indent a line | Press Tab in front of it, or Shift and Tab to go back. Enter keeps the indent of the line before. |
| Take back what you are writing | Press Ctrl+Z in the text |
| Take back what was saved | Click **Undo save**, also after a change of an agent. **Redo save** makes it again. |
| See a menu | Look beside its text, or below it in a narrow window. Drag the line between them to make one larger. The picture shows it as it was saved last. Choose another size of the screen there, or a language if the project has translations. |

![The panel Files, and a script in a tab beside the 3D view](screenshots/editor-script.png)

Scripts and entities lead to each other. Above the text of a script, **Used by** has a button for each entity of the open map whose type it defines. Click one to select the entity and see it in the map. If the row is too short, a button such as **+3** lists the others. For a view script, the row says whether it runs on this map in the game of each player. From an entity, the button beside **Script** in [**Properties**](#change-an-entity) opens its script. [`list-scripts`](commands.md) tells agents the same.

Files of [packages](packages.md) are in the folder **Packages**. You can read and copy them, but not change them. To replace a script of a package, make one that defines the same type. For other files, make one with the same name.

- Comments, texts, numbers, words of the language and names have different colors, in TOML files and scripts. Other files have one color.
- A file with a mistake is not saved. Below the text is what is wrong, in which line and what to write instead. Click it to go to that line. What you wrote stays.
- Each file has a tab beside **3D view**. A dot there means that something is not saved. Ctrl+S saves the file in front, and Ctrl+W or the middle mouse button closes it. While a file is in front, no key and no tool changes the map behind it.
- Before a tab or the window closes, or another project opens, the editor asks whether to save. On macOS, this also works for Command+Q, **Quit** in the Dock and logging out.
- The files that are open come back with the project, but not what you did not save.
- If an agent or a text editor changes the open file, the new text appears by itself. If you have written something too, choose **Keep mine** or **Take theirs**.
- A yellow text below names what doesn't work yet, such as a file that is still missing.
- A file that names others, such as a menu or `isotope.toml`, has to be saved before a file gets another name, because that can change there too.
- The picture follows changes of these files, but not those of a texture. Choose another size to see them.

## Add and remove packages

**View**, **Packages** opens a panel with the [packages](packages.md) of the project: who made each one, its license, where it came from, what it needs, and what is wrong with it, if anything. At first, it is closed. It opens in a tab beside **Entities**, like **Assets** and **Files**.

| To | Do this |
|---|---|
| Add a package from a file | Choose it under **Choose a file**, which lists the package files beside your projects, and click **Install**. |
| Add one from Git | Write its address into the field at the top, such as `https://github.com/ada/city-props`. Click **Find versions**, choose one, and click **Install**. If you know the version, you can write it instead. |
| Change to another version | Click **Other version** below the package, choose one, and click **Install**. Packages from a file don't have this button: install the other file instead. |
| Remove one | Click **Remove**. If something still uses the package, the editor says what, and asks first. |
| See a change that came through Git | Click **Refresh**. |

If a package needs others that the project lacks, the editor asks before it installs them too. If you cancel that, nothing changes. An address must not contain a password. A problem stays in the panel, with what to do about it, until you try again. Agents use the [commands](packages.md#use-one) that the buttons run.

## Models from Blender

While the window is open, save a Blender file in the folder `models` of the project. Its [model](models.md#from-blender) is then made by itself, one file at a time. If the open map [places it](#place-models), the window shows the new one at once, with its light and shadows, and a game that you started with **Play** shows it a moment later. You can go on working meanwhile.

- The bottom of the window says which file is being imported, and then how many triangles the model has, whether it was made lighter, and the first warning. **Hide** removes that line.
- If there is a problem, the window says what to do. That stays until the file has another result, or until you click **Hide**. The old model stays too.
- Files that were already new or changed when you opened the project are not imported by themselves, because a project from someone else should not start Blender without you. The window says how many there are. Click **Import** to import them. Files whose import failed are among them, so you can try again, such as after installing Blender. So are those whose model was deleted, or whose limits have changed.
- If you close the window or open another project, the import ends, and the old model stays.

## For developers

`crates/isotope_editor/src/window.rs` is the window. It draws only when something changes or moves, and while a game runs only when something changes. It looks four times a second whether anyone changed a file. It changes maps only by calling commands, so whatever a button does, an agent can do too. `crates/isotope_editor/tests/window.rs` uses it without a screen. In `window/`, `flat.rs` turns a map into the lines of a 2D view, once for each version, and `views.rs` draws them. `tool.rs` passes the mouse on to tools. `gizmo.rs` draws the handles that move, rotate and scale, and the label of a tool; `crates/editor_api/src/gizmo.rs` says what is under the pointer and what a drag means. `links.rs` finds the links and problems of entities. `ride.rs` has the slider that moves trains and doors, with the numbers that their types give with `EntityType::tours`, and `rides.rs`, one folder up, finds where trains go through walls, also for `compile-map`. `still_lights.rs` beside it has the lights that types give with `EntityType::gives_light`, once for each version of the map. `entities.rs` is the panel with their list, which draws only the rows that can be seen. `entity_rows.rs` says what they are, once for each version of the map. `crates/editor_api/src/icon_of.rs` chooses the icon of a type that names none. `crates/editor_api/src/marks.rs` says what has a mark and of which kind, for the window and for tools, and `marks.rs` in `window/` draws them in the 3D view and finds them under the pointer. The tools that place entities and models are in `crates/entity_tools`, and those for shapes are in `crates/shape_tools`, whose `hold.rs` decides what the handles of **Select** do, whose `pull.rs` has the squares for single values, whose `path.rs` changes the lines of paths for tools and commands, whose `owner.rs` gives shapes to entities, whose `group.rs` also reads and writes groups for the commands, and whose `alter.rs` lets the command `change-things` do what the tools do. The tool that draws paths is in `crates/path_tools`, whose folder `sets` has what it lays along them, as groups. `follow.rs` prepares each new version on a thread of its own, with half of the processor's cores for the final light, so that the window stays smooth. A new version is also one where only a script or a placed model has another file. `crates/map_build/src/relight.rs` moves lights in light that is already calculated: it takes away what they gave directly, and adds what they give now. `agents.rs` lets agents into the open project and tells them where this window is, `question.rs` asks whether a command of an agent may run, `seen.rs` tells an agent what the person sees, and `pointing.rs` lets one select things and move the camera. `acts.rs` says once what each entry of a menu does, when it can be used and why not, for the menus and for buttons elsewhere. `menus.rs` is the menu bar, with the keys that egui lacks. `ribbon.rs` has the tools and the buttons beside the menus, and `crates/editor_api/src/ribbon.rs` draws the groups, also those of tools. Its icons are in `crates/ui_egui`, whose [notes](../crates/ui_egui/fonts/README.md) say how to add one. The controls of the window and of its modules explain themselves with tooltips, and `crates/isotope_editor/tests/hints.rs` fails for one without. `play_menu.rs` has the choices in the menu **Play**. `trial.rs`, one folder up, starts this same program again with the command `play-map`: a process of its own can crash without the editor, and one executable stays enough. The game ends when its standard input does, which the system closes together with the editor. `apart.rs` runs commands that can take minutes, such as `install-package`, in the same way, one at a time, and the bottom of the window says which one runs. With several players or a bad connection, that game runs a server on a thread of its own (`together.rs`), and starts this program once more for each other player. `crates/game_start` has the code that starts the game for both programs. `properties.rs` is the panel with the properties: it finds each line again in the newest version of the map before it asks for `edit-map`. `sheet.rs` says which rows it has, from what `crates/map_text/src/statements.rs` and the types of entities describe, so new statements appear by themselves. `crates/editor_api/src/fields.rs` draws the table. `pictures.rs` reads the materials, and draws the models with the renderer `soft`: on a thread of its own, large files last, only while something in view shows them, and only the pictures that can be seen. It keeps small copies of at most about a thousand, and the larger one only while someone points at it. `model_view.rs` draws the large picture of a model that people can turn. Each model in view has a thread of its own, which keeps the model and the renderer `soft` between pictures, draws only the newest view that was asked for, and follows the files. An animation gives up to 20 pictures a second. `crates/editor_api/src/choose.rs` draws the list for tools and for the panel **Assets**, which is in `crates/asset_browser`. There, `preview.rs` shows one model and `sounds.rs` the rows of sounds; both only ask `editor_api::Library` for what is in view. In `window/`, `listing.rs` finds what the project has, uses and misses, `limits.rs` compares a model with its limits, and `hearing.rs` plays sounds. `light.rs` has the rows that only lights have, such as where the sun stands. It lets `follow.rs` show a draft of the map while someone still changes one. `models.rs` looks for saved Blender files about once a second and imports them, on a thread of its own. `files.rs` in `window/` reads the other texts of the project for panels, together with the map, and draws a menu on a thread of its own, once for each change. The panel **Packages** is in `crates/package_panel`, which knows only what the commands answer. The panel **Files** is in `crates/project_texts`. It gets the colors of a language from a module that adds them to `highlight_api::Highlighters`; `crates/highlight_toml` has those of TOML, and each scripting language brings its own. `scripts.rs` in `window/` opens a script there, with `Panel::open_file`, and `crates/editor_api/src/map_scripts.rs` finds the scripts of a map, for this panel and for `list-scripts`. `docking.rs` arranges the panels with [egui_tiles](https://github.com/rerun-io/egui_tiles), and `WindowLayout` in `crates/project` is what the editor keeps of that.

A new button needs a line in `crates/isotope_editor/tests/buttons.rs`, with its command or the reason why it needs none.

### Panels, menu entries and tools of modules

A module can add them without changes to the window: see [Add a panel to the editor](../AGENTS.md#add-a-panel-to-the-editor) and [Add a menu entry or a tool to the editor](../AGENTS.md#add-a-menu-entry-or-a-tool-to-the-editor). A menu entry names its menu, and a menu that the window lacks appears. A tool names its icon and its group in the ribbon. Without that, it has building bricks as its icon and is in the group **Modules**. Click a tool to choose it, and again to put it away. Beside the tools, the ribbon has the groups that a tool adds in `options`, such as its grid. A tool can return a `Gizmo`, which is arrows, rings or cubes to drag, and a `label`, a few words beside a place in the map. All four views show both. The boxes and shapes come from such a module too, `crates/shape_tools`.

Panels are closed at first, and open in tabs beside **Entities**. If someone has arranged the window before a panel existed, it opens on the right. All three change things only by asking for commands. Those commands reach only the open project, and those that need a confirmation are refused. The bottom of the window shows the result or the error of the last command, whichever button it came from. A panel also gets it in `answer`.

### Why egui

Games draw their menus and HUD with our own crate [`ui`](interface.md). The editor uses [egui](https://github.com/emilk/egui) through `crates/ui_egui`, which draws it with any of our renderers. Besides that, only panels for the editor know egui.

We built the same small window with both, with a map, a list of its entities and a form for their properties. The code is [in the history](https://github.com/Redouane64/Isotop/tree/2b9e774170987136df0954168ec8f60bbbaf74f1/samples/interface).

| | Our `ui` | egui 0.38 |
|---|---|---|
| Drawn by our renderers | Yes | Yes |
| Lists that scroll, panels that resize, number fields, menus, selecting and copying text | Would have to be written | Included |
| Screen readers | Would have to be written | It describes the window for them, but we don't pass that on yet |
| Size of the sample program | 3.7 MB | 7.1 MB, or 6.4 MB without its own fonts |
| More libraries to trust and update | None | About 45 |
| Licenses | Ours | All allow what ours does |

An editor is mostly lists, panels and forms, so writing them ourselves would take long and gain nothing. The price is a larger editor; games and servers stay as they are. We leave out egui's own fonts and use ours. Text from right to left has not been tried in egui. Text fields work with input methods, for example for Japanese, but our fonts have no Chinese, Japanese or Korean characters yet, so the editor shows boxes instead.
