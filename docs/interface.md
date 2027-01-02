# Text and interface

The crate `ui` draws text, pictures, boxes and lines on top of the 3D view. The loading screen, the crosshair and the debug view use it, as do [menus](menus.md) and the [console](console.md), and the rest of the HUD will. It looks the same with every renderer.

Nothing is kept between frames: the game says in every frame what is on the screen.

    let screen = ui.begin([1920, 1080], window.scale());
    let panel = screen.place(vec2(0.0, 1.0), vec2(200.0, 40.0));  // bottom left
    ui.fill(panel, [0, 0, 0, 160]);
    ui.text(panel.shrink(8.0), "Score 100", &TextStyle::default());
    let overlay = ui.finish(renderer)?;                           // goes into the Frame

## Buttons and text fields

    if ui.button("quit", panel.cut_top(32.0), "Quit") {
        // Clicked, or chosen with a key.
    }
    if ui.text_field("name", panel.cut_top(32.0), &mut name, 32) {
        // Enter was pressed. `name` changes while the person types.
    }

The first text is an id. It stays the same from frame to frame, and nothing else on the screen has the same one.

Pass the events of the platform to `ui.event`. A menu then works with each of these alone:

| | Move the focus | Choose | Go back |
|---|---|---|---|
| Mouse | Point at it | Left button | |
| Keyboard | Arrow keys, Tab, Shift+Tab | Enter, Space | Escape |
| Controller | Directional pad, left stick | Lower button | Right button |

Call `ui.repeat(now)` before each frame, so that the arrow keys and the directional pad act again and again while someone holds them.

`ui.is_back()` says whether someone asked to go back. `ui.set_focus("name")` moves the focus, such as to the text field of a chat that just opened.

For something that looks different, draw it yourself and call `ui.interact(id, rect)`. It says whether it has the focus, is held down, or was chosen. For something with a value, such as a slider, `ui.interact_steps` also counts how often the left and right keys were pressed, and `ui.drag()` says where the mouse went. `ui.interact_text` and `ui.edited_text` are a text field without a look.

`ui.scroll(area, height, &mut offset, |ui, whole| ...)` shows a part of something taller than its place. The wheel moves it, and the keys bring what they choose into sight.

Something that scrolls by itself, such as a long history of which only a part is laid out, asks `ui.interact_view` how far the wheel, the arrow keys, Page Up and Page Down went. The mouse uses it without taking the focus away from a text field.

[Menus](menus.md) are made of these. Games describe them in files.

The game passes events to `ui` only while a menu is open. The loading screen, the crosshair and the debug view have nothing to choose.

### Writing

A text field knows these keys, and the arrow keys and Delete repeat while someone holds them:

| | |
|---|---|
| Left, Right, Home, End | Move the caret. With Shift, they select. |
| Mouse | A click puts the caret there. Dragging, or a click with Shift, selects. |
| Backspace, Delete | Delete what is selected, or the letter before or after the caret |
| Control+A, C, X, V | Select everything, copy, cut and paste. On macOS, Command works too. |

Call `ui.exchange(window)` before each frame. It connects text fields with the clipboard, and with input methods, which write Chinese, Japanese and Korean. What an input method is putting together shows at the caret with a line below it, and is part of the text once it is finished. Input methods are off while no text field has the focus, because they would take keys away from the game.

Pasted text can come from anywhere. It becomes one line without control characters and without characters that turn the direction, and it ends where the field is full.

The engine's fonts lack the letters of these three languages. A game that wants them needs [a font](#fonts) with them.

## Sizes

All sizes are in units. A unit is one pixel at a scale of 100% and 1.5 pixels at 150%. The scale comes from the system, as the person set it for that screen. At least 480 x 270 units always fit: in a smaller window, everything shrinks.

Letters are drawn anew for each size and never stretched, and boxes end at whole pixels. So both are sharp at any scale.

## Text

Any Unicode text can be drawn. Letters join, and Arabic runs from right to left, also in the middle of other text. Lines that are too long break between words. If there is no space for more lines, `ui.fit` finds letters that are small enough, as the labels of buttons and menus do. A text that starts with a right-to-left letter lies on the right, unless `Align` says otherwise.

A letter that no font has shows as a box. The engine's fonts have Latin, Greek, Cyrillic and Arabic letters, but no Hebrew, Chinese, Japanese or Korean ones yet.

### Several looks in one text

`ui.parts` writes a text whose parts have their own font, size and color. They break into lines together:

    ui.parts(area, &[
        Part { text: &untrusted(name, 32), style: TextStyle { face: Face::BOLD, ..style } },
        Part { text: ": ", style },
        Part { text: &untrusted(message, 200), style },
    ]);

### Text from other players

Drawing any text is safe: control characters are left out, and nothing after 8192 characters is drawn. But a name could still pretend to be something else, by turning the direction of the text after it or by adding lines. Pass every part that comes from a player or a server through `untrusted` before you put it together with other text:

    let line = format!("{}: {}", untrusted(name, 32), untrusted(message, 200));

It returns one line of limited length that can't change the order of what is around it. It does not stop players from choosing names that look alike.

## Fonts

A project replaces the engine's font with a file of its own, `fonts/interface.ttf`. Letters that it lacks still come from the engine's fonts. While the game plays a project, a change to a font shows at once, and so does a new one.

It can bring more of them. `fonts/bold.ttf` replaces the engine's bold letters, and any other file in the folder, such as `fonts/title.ttf`, is there under its name, here `title`. Letters that it lacks come from `interface.ttf`, and then from the engine's fonts. A game can have up to 16 fonts with these two, and the first ones by name count. A name has up to 32 small letters, digits, `-` and `_`. `check-project` lists fonts that are left out. Other files, such as the license of a font, can lie beside them. `ui.face("title")` finds one for a `TextStyle`, and [view scripts](view-scripts.md#blocks-of-texts) name them too. `Fonts` in `crates/game_client` loads them.

Only a project has fonts, and [packages](packages.md) can't bring any, so the letters of a game never change because of one. Exported games and [downloads from servers](servers.md) contain those of the project.

Each file must be a TrueType font (`.ttf`) of up to 8 MiB. Fonts with PostScript outlines, usually `.otf`, are refused, because we test only TrueType ones with hostile input. A broken font is reported in the log, and the engine's own is used instead.

A character that no font has is drawn as an empty box. The engine's fonts have Latin, Greek, Cyrillic and Arabic letters, and signs such as `•`, `…` and `€`, but not `●`, `★` or Chinese. `check-project`, and whatever changes a file, warn about such characters in the texts of menus, in the files of the folder `texts`, and in what scripts and view scripts show between quotes, with the line and the character, such as `"●" (U+25CF)`: at most 5 for a file. A character counts as fine if any font of the game has it, so give it to `fonts/interface.ttf` if texts without a font of their own use it. `ui::missing_letters` finds them.

The engine's fonts are part of the program, 394 KB in all, of which the bold ones take 197 KB, so nothing has to be installed. [Their page](../crates/ui/fonts/README.md) says where they are from, and has their license.

## Round corners

`ui.fill_round` and `ui.frame_round` draw boxes and their edges with round corners, smooth at any scale. Without a radius, they draw the same as `ui.fill` and `ui.frame`.

## Crosshair

Four white lines with a dark edge show the middle of the screen while a map is open. It is what the player looks at, for example to use a button. `views::crosshair` in `crates/game_client` draws it with `ui.cross`, which keeps it exactly in the middle at any size and scale. A game can [hide it](projects.md#choices-for-all-maps-or-one).

## Effects

Scripts can [flash, cover and shake the view and write messages](scripts.md#players). `Effects` in `crates/game_client` draws them: flashes and covers below the crosshair, and messages above them, in the upper middle.

## Displays of a game

[View scripts](view-scripts.md) of a project draw texts, boxes and [blocks of texts](view-scripts.md#blocks-of-texts). `views::shapes` in `crates/game_client` shows them, below the messages and above everything else. That is how a game shows a score, a battery or [the shots that are left](weapons.md#the-parts). The engine has no such displays of its own.

## Debug view

F3 shows the average and the slowest time of the last frames, and the player's position in metres. Pressed again, it also opens the [performance view](performance-view.md), which shows where the time goes. The third time, the [network view](network-view.md) takes its place, which shows how good the connection is, and the fourth time hides everything. They are off when the game starts, and a game can [keep players from opening them](projects.md#choices-for-all-maps-or-one).

## How renderers draw it

`render_api::Overlay` holds triangles in pixels, with a texture and a color. Every renderer draws them in order on top of the 3D view. The pictures of letters are ordinary textures, so renderers know nothing about text.

## Why these libraries

| Library | Does | License |
|---|---|---|
| `harfrust` 0.16 | Reads fonts, and chooses and places letters, as HarfBuzz does | MIT |
| `unicode-bidi` 0.3 | Finds the order of text in both directions | MIT or Apache 2.0 |
| `zeno` 0.3 | Draws outlines smoothly | MIT or Apache 2.0 |

`cosmic-text` and `parley` do all of this and more, such as rich text and the fonts of the system. They consist of about 35 and 45 libraries. These three add 12 in all to the game, and what was missing, such as breaking lines, is about 200 lines of our own.

We measured small programs that only shape and outline a word. `harfrust` made one 1.3 MB larger and `cosmic-text` 2.3 MB. `rustybuzz`, from which `harfrust` was made, added 0.8 MB, but its last release is from 2024. The whole interface makes the game 1.9 MB larger, to 7.1 MB on Linux without symbols.
