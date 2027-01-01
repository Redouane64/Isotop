# View scripts

View scripts add to what a player sees and hears, such as a display of the speed or of a battery. They are text files in the folder `view-scripts` of a [project](projects.md), written like the [other scripts](scripts.md), but they run somewhere else and have [functions of their own](view-functions.md):

| | Scripts | View scripts |
|---|---|---|
| Folder | `scripts` | `view-scripts` |
| Run | Once, on the server | In the game of every player |
| Decide | What happens in the world | What this player sees and hears, and when a menu opens |
| Functions | [Functions for scripts](script-functions.md) | [Functions for view scripts](view-functions.md) |

A view script can't change what happens in the world. It only shows things, and [asks for what a menu could](#keys-settings-and-menus). It comes from the player's own project folder, and [never from a server](multiplayer-security.md#for-the-player) so far, and a dedicated server doesn't run it.

All view scripts of a project run in all its maps, unless `view_scripts` in [`isotope.toml`](projects.md) chooses some of them, for all maps or for one. They start afresh with every game.

## Your first view script

This shows the battery of [the torch](item-scripts.md#your-first-item) while the player holds it, as a bar that turns red near the end. Save it as `view-scripts/battery.luau`:

```luau
function draw()
	local charge = own_state("charge")
	if charge then
		local color = if charge < 10 then vector.create(200, 0, 0) else vector.create(217, 153, 51)
		draw_box("bottom", 124, 14, 0, 0, vector.zero, 0.5)
		draw_box("bottom", 2 * charge, 10, 0, -2, color)
	end
end
```

`own_state` reads a number that the [script of the item](item-scripts.md#what-it-remembers) in the player's hand keeps, here `charge`, which begins at 60. It returns nothing if the item has no such number or the hands are empty. `own_item` tells the name of the item.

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

## What the server shares

A view script knows nothing of the properties of entities, unless the script of their type [shares them](scripts.md#sharing-values-with-players). With `share("charge")` there, this shows how full the generator is that the map calls `main`:

```luau
function draw()
	local charge = shared_value("main", "charge")
	if charge then
		draw_text("top right", `Generator: {charge // 1} %`)
	end
end
```

`shared_value` returns nothing until the server has told the value, soon after the game begins. A change arrives a moment after it happened, and quick ones in between can be left out. When no entity has that name any more, it returns nothing again.

## Chat and a list of players

A view script can read [what a script on the server sent](scripts.md#players-who-write-to-each-other) to this player, and who plays. The engine shows neither by itself, and without a script on the server that passes texts on, nobody gets any. Players write their texts in a [menu](menus.md) with a part of the kind `say`.

The last 200 texts stay, also when the server goes on with another map. Who wrote an old one keeps their number there.

This shows each of the last 5 texts for 10 seconds, the newest at the bottom:

```luau
-- Bytes in a row. A text can have 200, but `draw_text` takes at most 150.
local ROW = 60

-- Never cuts a letter in two, which can have up to 4 bytes.
local function rows(text)
	local all = {}
	while #text > ROW do
		local next_row = utf8.offset(text, 0, ROW + 1)
		table.insert(all, text:sub(1, next_row - 1))
		text = text:sub(next_row)
	end
	table.insert(all, text)
	return all
end

function draw()
	local up = -20
	for place = 1, 5 do
		local text, from, name, channel, seconds = heard_text(place)
		if not text or seconds > 10 then
			break
		end
		local all = rows(text)
		for i = #all, 1, -1 do
			draw_text("bottom left", all[i], if from then 12 else 0, up, 14)
			up -= 18
		end
		if from then
			-- Anyone can have a name that ends with "(team)", but not its color.
			local is_team = channel == "team"
			local who = if is_team then `{name} (team)` else name
			local color = if is_team then vector.create(120, 255, 120) else vector.create(255, 220, 0)
			draw_text("bottom left", who, 0, up, 14, color)
			up -= 18
		end
	end
end
```

![](screenshots/chat.png)

Strangers write the texts and choose their names, so a script has to be ready for anything:

- **Long texts:** `draw_text` fails for more than 150 bytes, and then the script rests. So anyone could stop a script that draws whole texts.
- **False names:** draw the name on its own, in a place or a color that no text can have. In one line with the text, `Anna: I give up` could come from anyone. What the game itself says has no name.
- **Braces:** give a text or a name to [`translate`](view-functions.md#translate) only in its list of values, never as the text. `{` and `}` in it would be a mistake. `draw_text` takes them as they are, but shows the translation of a text that is the same as one of the game.

This one lists everyone with their points and the delay of their connection, as long as the player holds the key of [an own action](controls.md) called `players`:

```luau
function draw()
	if not is_held("players") then
		return
	end
	local all = players()
	draw_box("top", 440, 20 * #all + 20, 0, 30, vector.zero, 0.6)
	for i, number in all do
		local down = 20 + 20 * i
		local is_own = number == own_number()
		local color = if is_own then vector.create(255, 220, 0) else vector.create(255, 255, 255)
		draw_text("top", player_name(number), -90, down, 14, color)
		draw_text("top", tostring(player_column(number, "points") or 0), 90, down, 14)
		local delay = player_delay(number)
		if delay then
			draw_text("top", `{math.round(delay * 1000)} ms`, 170, down, 14)
		end
	end
end
```

The points come from a script on the server: `set_column(player, "points", 3)`. `is_muted` tells whom this player doesn't want to hear.

## Places on the screen

A script names one of seven places: `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` and `bottom right`. Texts and boxes lie at that edge or corner in a window of any size. `right` and `down` move them from there, so -30 for `down` is higher up. Lengths are in [units](interface.md) that are the same on every screen. At least 480 x 270 fit.

`show_text` on the server uses the same places. Later things cover earlier ones, and files draw in the order of their names.

## Mistakes and limits

The log names the file and the line of a mistake. `compile-map` and `screenshot` read the scripts too. `compile-map` and `check-project` list those that are left out, and [wrong names](scripts.md#mistakes) in the others, such as a property in `shared_value` that no type shares. `compile-map` also warns if an entity of the map has that name, but its type doesn't share the property. The game and the other scripts go on.

A script that makes a mistake while the game plays, or reaches a limit, rests and then goes on. Each rest is twice as long as the last, from a thirtieth of a second up to about a minute, until the script has worked for a minute. What it drew disappears with the second rest. After a limit the script starts from the beginning, so it forgets its variables. After a mistake it keeps them.

A changed script [counts at once](scripts.md#change-a-script-while-you-play), while the game runs.

- **Time:** all view scripts together get 2 milliseconds for a call of each. When these are over, the others wait for the next time and go first there, and what they drew stays. One call can take 4 milliseconds, and so can the part outside `draw` when a script starts again. [Pauses](scripts.md#limits) that the system makes count as little as on the server.
- **Memory:** 4 MB for each script.
- **Files:** 16 in a project.
- **Drawing:** 256 texts and boxes, and 4096 bytes of text, both in equal parts for all scripts. Together, boxes can fill the screen twice. More are left out.
- **Requests:** 4 in a second for all scripts together. More are left out.
- **Sounds:** 4 new ones each time, and 32 different ones in a game, for all scripts together. When too many sounds play at once, these go first.
- **The log:** 100 lines a minute for all scripts together.

What else a script [can use](scripts.md#what-a-script-can-use) is the same as on the server.

`isotope-editor screenshot` with `--moves` shows what view scripts draw, but only in pictures from the player's own eyes.
