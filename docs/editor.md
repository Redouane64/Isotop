# The window of the editor

    isotope-editor --edit my-game

This opens the project in the folder `my-game` and shows its start map in 3D. Without a name after `--edit`, the window first lists your projects, to open one or make another. Add `--workspace FOLDER` before it if you are not in the folder that holds your projects. In this repository, try:

    cargo run --release -p isotope_editor -- --workspace examples --edit test-level

![The window with 2D views, and a crate that is selected](screenshots/editor.png)

The window follows the file of the map. Whoever changes it, a coding agent, a [command](commands.md#change-a-map) or you in a text editor, the change appears by itself: first in a coarse light, then as the game shows it. If the map has a mistake, the window names the file and the line, and keeps showing the last version that worked.

| To | Do this |
|---|---|
| Look around | Hold the right mouse button and move the mouse |
| Fly, also through walls | Meanwhile, press W A S D, E for up and Q for down. Shift is faster. |
| See what changed | **Look at the change** moves the camera to the first shape that the last change added or replaced |
| Take a change back | **Undo**, or Ctrl+Z. It takes back what `edit-map` did, also if an agent used it. |
| Make it again | **Redo**, Ctrl+Y or Ctrl+Shift+Z |
| Use shortcuts on another keyboard | They go by the letter on the key. The keys to fly go by their position, so that they are next to each other on every keyboard. |
| Let a coding agent work | Tick **Let agents connect**. The terminal where you started the editor shows [how to connect one](agents.md). |
| Open another map | Click it in the list |
| Open another project | Click it under **Project**, which lists those in the same workspace |
| Make a project | Click **Project**, write a name for its folder and who makes it, and click **Create**. It then opens. Its license is "All rights reserved" until you [change it](projects.md#project-settings). |
| Look at an entity | Click it in the list. That shows its properties, and moves the camera to it if it has shapes. |

## Arrange the panels

The map stays in the middle. Everything around it can move, also the panels that modules add.

| To | Do this |
|---|---|
| Move a panel | Drag its tab. A coloured area shows where it will go. Press Escape to leave it where it was. |
| Put it beside the map | Drop it on the map, close to the side that you want |
| Give it a whole side of the window | Drop it at the very edge of the window |
| Put it into tabs with another | Drop it in the middle of the other panel, or on its tab. Close to an edge of the other panel, it goes beside it. |
| Move all tabs of a place at once | Drag the empty part next to them |
| Resize | Drag the line between two parts. A double click makes both equal. |
| Close or open one | Click the cross in its tab, or tick it under **Panels**. It opens again where it was. |
| Start again | **Panels**, **Reset layout** |

The editor keeps the arrangement for each project, and whether the [2D views](#2d-views) are on, in the folder `.isotope`, which does not go into Git. If that file is damaged, you get the arrangement from the start.

## 2D views

Tick **2D views** at the top right to see the map from three more sides next to the 3D view: from above, from the front and from the right. They show the outlines of all shapes, also of those behind others.

| To | Do this |
|---|---|
| Move a view | Drag it |
| Zoom | Turn the mouse wheel. What is under the pointer stays there. |
| Select an entity | Click one of its shapes or its mark, as in the list. If several are there, the smallest comes first, and another click selects the next one. |

| Colour | What it is |
|---|---|
| Gray | Shapes of the world, water and ladders |
| Blue | Shapes of entities, and the areas of triggers. An entity without shapes has a square with its name, if it has a place: the property `origin`, or `min` and `max`. |
| Orange | The selected entity |
| Green | Where players start, and where they look |
| Yellow | Lights |
| Pink | The camera of the 3D view, and where it looks |

The name of each view also says how far apart the lines of its grid are. Every tenth line is brighter, and the lines through 0 are the brightest.

Undo refuses if the map was changed in another way since, such as in a text editor, so that this work is not lost.

If the editor or the computer stops suddenly, there is nothing to save or repair. The file of the map always holds a complete version, at worst without what was changed in the last seconds, and undo still works. The window opens again at the map and the place where you left it.

## Build with the mouse

Choose a tool in the tool bar at the top, and click it again to put it away. While one is chosen, it gets the left mouse button in all four views, so move the 2D views with the right or middle one. Whatever would change is orange. Each change is one line in the file of the map, and one step to undo.

| To | Do this |
|---|---|
| Make a box | Choose **Box** and drag from one corner to the other. In a 2D view, the box is as deep as the last one that you made or changed, and at the same place; the first goes from 0 to 1. In the 3D view, it stands on the surface where you start. |
| Choose its texture | Write the name next to **Texture**, or click **In this map** to choose one that the map already has |
| Select a shape | Choose **Select** and click it. In a 2D view the smallest comes first, in the 3D view the nearest, and another click selects the next one. |
| Move it | Drag it by its middle. Something that you just selected this way can move at once. |
| Resize it | Select it first, and then drag an edge or a corner |
| Delete it | Select it and press Delete, or Backspace |
| Choose the grid | Click a size next to **Grid**. Sides go to its lines when you drag them. A shape moves by whole steps, so one that is off the grid stays as far off it. |

All shapes can be moved. Those with `min` and `max` can also be resized, unless they have a `turn`, `pitch` or `roll`. Water and ladders can't be selected yet.

A change that would break the map is refused, such as taking away the floor under the only spawn. If someone else changes the map while you drag, both changes stay; if they changed the same shape, yours is dropped.

The window can't turn or cut shapes yet, or change properties.

## For developers

`crates/isotope_editor/src/window.rs` is the window. It draws only when something changes or moves, and looks four times a second whether anyone changed a file. It changes maps only by calling commands, so whatever a button does, an agent can do too. `crates/isotope_editor/tests/window.rs` uses it without a screen. In `window/`, `flat.rs` turns a map into the lines of a 2D view, once for each version, and `views.rs` draws them. `tool.rs` passes the mouse on to tools. `docking.rs` arranges the panels with [egui_tiles](https://github.com/rerun-io/egui_tiles), and `WindowLayout` in `crates/project` is what the editor keeps of that.

A new button needs a line in `crates/isotope_editor/tests/buttons.rs`, with its command or the reason why it needs none.

### Panels, menu entries and tools of modules

A module can add them without changes to the window: see [Add a panel to the editor](../AGENTS.md#add-a-panel-to-the-editor) and [Add a menu entry or a tool to the editor](../AGENTS.md#add-a-menu-entry-or-a-tool-to-the-editor). The menu **Modules** and the tool bar appear only if there is something in them. Click a tool to choose it, and again to put it away. The tool bar also has what a tool shows in `options`, such as its grid. The boxes and shapes come from such a module too, `crates/shape_tools`.

Panels are closed at first, and open on the right. All three change things only by asking for commands. Those commands reach only the open project, and those that need a confirmation are refused. The bottom of the window shows the result or the error of the last command, whichever button it came from.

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

An editor is mostly lists, panels and forms, so writing them ourselves would take long and gain nothing. The price is a larger editor; games and servers stay as they are. We leave out egui's own fonts and use ours. Text from right to left has not been tried in egui.
