# Performance view

It shows where the time of each frame goes and what takes memory, while the game runs. Exported games have it too.

## Open it

Press F3 while playing, with no menu open:

1. The first time, a short text shows how long frames take and where the player is.
2. The second time, the performance view opens below it.
3. The third time, the [network view](network-view.md) takes its place. It tells whether the connection is what makes a game stutter.
4. The fourth time, everything closes.

While it is closed, nothing is measured, and it costs next to nothing.

## Read it

The graph has a bar for each of the last 120 frames, the newest on the right. A bar is as high as the frame was long, and each color in it is a module. The bright line is at 16.7 ms: a game with 60 frames in a second stays below it. The number at the top changes when a slow frame would not fit.

The table below names the colors, with the average and the slowest time of each module in these frames. The numbers change four times a second.

- The six modules that take the most time have colors. The others share the light gray one.
- `waiting` is the dark gray one: the time until the next frame, or until the screen took the picture. A frame with much of it is not slow because of a module.
- `game_client` has what the client does itself, and what no module measured.
- `session` is the client's side of the connection: it reads and sends packets, and moves the player ahead of the server's answer.
- `loading` is the model of something to hold or throw, which is loaded when someone first has it.
- `performance view` is what this view needs to prepare its own picture. The renderer then draws it with the rest, so that part counts as the renderer's.
- What a module lets another one do counts for that one.

Below that are counts of the last frame, such as entities, and memory in MB. If the window is too low, the last line of a list says how many are missing.

Not in it is what happens beside the frames: work on other threads, such as preparing a map or mixing sounds, and work on the graphics card. When the graphics card is what makes a game slow, much of the time is usually `waiting`, or the renderer's.

## The saved report

When the view closes, or the game ends while it is open, a report is saved as JSON beside the [logs](commands.md#logs-and-crash-reports). It is called `isotope-game-performance-` with a number, or `isotope-editor-performance-` for a map that was played from the editor. The log says where it is, and the 10 newest are kept.

It covers up to the last 3600 frames, which is a minute at 60 in a second: the average and the slowest time of each module and the one that only 1 frame in 100 exceeded, the counts, and the 10 slowest frames with what each module needed in them. Like the logs, it stays on the computer of the player.

Coding agents get the same report from the command [`measure-game`](commands.md), without a window.

## In a game of your own

F3 works for players unless the project says otherwise, for all maps or [single ones](projects.md#choices-for-all-maps-or-one):

    [play]
    debug_view = false

Then a game can still open the view in its own way, with the request `show performance`. It opens the view, or closes it if it is open. A [button of a menu](menus.md#what-buttons-do) or a [key](controls.md) can ask for it:

    [measure]
    label = "Show performance"
    keys = ["F9"]
    request = "show performance"

## Measure a module

What a module measures shows up in the view and in reports by itself, under the name that it gives:

    // Until the end of the scope.
    let _time = measurements::time("monsters");
    measurements::add("Monsters that think", 3);        // adds to a number of this frame
    measurements::set("Monsters", 12);                  // says how many there are
    measurements::set_bytes("Paths of monsters", 4096); // says how much memory something takes

Use the name of the module for the time. Outside a measured frame, these calls do nothing. `measurements::is_on` tells whether a frame is being measured, for what takes long to count. They hold for the thread of the frames only. The documentation of `crates/measurements` says more.
