# View scripts

View scripts add to what a player sees and hears, such as a display of the speed or the ammunition. They are text files in the folder `view-scripts` of a [project](projects.md), written like the [other scripts](scripts.md), but they run somewhere else and have [functions of their own](view-functions.md):

| | Scripts | View scripts |
|---|---|---|
| Folder | `scripts` | `view-scripts` |
| Run | Once, on the server | In the game of every player |
| Decide | What happens in the world | What this player sees and hears, and when a menu opens |
| Functions | [Functions for scripts](script-functions.md) | [Functions for view scripts](view-functions.md) |

A view script can't change what happens in the world. It only shows things, and [asks for what a menu could](#keys-settings-and-menus). It comes from the player's own project folder, never from a server, and a dedicated server doesn't run it.

All view scripts of a project run in all its maps, unless `view_scripts` in [`isotope.toml`](projects.md) chooses some of them, for all maps or for one. They start afresh with every game.

## Your first view script

This warns when there are few shots left. Save it as `view-scripts/warning.luau`:

```luau
function draw()
	local magazine = own_ammunition()
	if magazine and magazine < 3 then
		draw_box("middle", 120, 24, 0, 80, vector.create(160, 0, 0), 0.6)
		draw_text("middle", "Reload!", 0, 80, 16)
	end
end
```

The engine calls `draw` 60 times a second. What it draws stays on the screen until the next call, so draw everything each time. A script can remember things in its variables.

`examples/test-level/view-scripts/speed.luau` shows how fast the player goes.

## Keys, settings and menus

A display can tell people which key to press, as they have set it, and react to it:

```luau
function draw()
	local key = key_of("map")
	if key then
		draw_text("bottom right", `Map: {key}`, 0, 0, 14)
	end
	if was_pressed("map") and setting("volume") > 0 then
		play_sound("paper")
	end
end
```

- `key_of` works for every action in [the file of the game's controls](controls.md), and without a file for [those of the engine](controls.md#the-keys-of-the-engine).
- `is_held` and `was_pressed` only know the actions that are the game's own. They tell what happened since the last call of `draw`, before the server knows.
- `setting` reads any [setting](settings.md) of the engine or the game.
- `translate` returns a text in [the language of the player](translations.md#in-scripts), with values for its changing parts. `draw_text` finds whole texts by itself.
- `request` asks for [what a button of a menu can do](menus.md#what-buttons-do), such as `open map`, 4 times a second for all scripts together. With `press flare` it presses an action, so the server hears of that.

## Places on the screen

A script names one of seven places: `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` and `bottom right`. Texts and boxes lie at that edge or corner in a window of any size. `right` and `down` move them from there, so -30 for `down` is higher up. Lengths are in [units](interface.md) that are the same on every screen. At least 480 x 270 fit.

The engine shows the ammunition at the bottom right, and `show_text` on the server uses the same places. Later things cover earlier ones, and files draw in the order of their names.

## Mistakes and limits

The log names the file and the line of a mistake. `compile-map` and `screenshot` read the scripts too, and `compile-map` lists those that are left out. The game and the other scripts go on.

A script that makes a mistake while the game plays, or reaches a limit, rests and then goes on. Each rest is twice as long as the last, from a thirtieth of a second up to about a minute, until the script has worked for a minute. What it drew disappears with the second rest. After a limit the script starts from the beginning, so it forgets its variables. After a mistake it keeps them.

A changed script is read when the game starts again.

- **Time:** all view scripts together get 2 milliseconds for a call of each. When these are over, the others wait for the next time and go first there, and what they drew stays. One call can take 4 milliseconds, and so can the part outside `draw` when a script starts again. [Pauses](scripts.md#limits) that the system makes count as little as on the server.
- **Memory:** 4 MB for each script.
- **Files:** 16 in a project.
- **Drawing:** 256 texts and boxes, and 4096 bytes of text, both in equal parts for all scripts. Together, boxes can fill the screen twice. More are left out.
- **Requests:** 4 in a second for all scripts together. More are left out.
- **Sounds:** 4 new ones each time, and 32 different ones in a game, for all scripts together. When too many sounds play at once, these go first.
- **The log:** 100 lines a minute for all scripts together.

What else a script [can use](scripts.md#what-a-script-can-use) is the same as on the server.

`isotope-editor screenshot` with `--moves` shows what view scripts draw, but only in pictures from the player's own eyes.
