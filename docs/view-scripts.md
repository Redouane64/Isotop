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

This shows each of the last 10 texts for 10 seconds, the newest at the bottom:

```luau
function draw()
	start_block("bottom left", 300, 0, 0, 4, 200)
	-- The oldest first, because each text goes below the last one.
	for place = 10, 1, -1 do
		local text, from, name, channel, seconds = heard_text(place)
		if text and seconds < 10 then
			-- Fades out in its last second.
			local opacity = math.min(10 - seconds, 1)
			if from then
				-- Anyone can have a name that ends with "(team)", but not its color.
				local is_team = channel == "team"
				local who = if is_team then `{name} (team)` else name
				local color = if is_team then vector.create(120, 255, 120) else vector.create(255, 220, 0)
				add_text(who, 14, color, "bold", opacity)
				add_part(" ")
				add_part(text)
			else
				add_text(text, 14, vector.create(190, 190, 190), nil, opacity)
			end
			add_box(vector.zero, 0.5, 6)
		end
	end
end
```

![](screenshots/chat.png)

[The next part](#blocks-of-texts) explains the block. Strangers write the texts and choose their names, so a script has to be ready for anything:

- **Long texts:** `add_text` and `add_part` take any text. `draw_text` fails for more than 150 bytes, and then the script rests. So anyone could stop a script that draws whole texts with it.
- **False names:** give the name a color or a font that no text can have, as here. If both look the same, `Anna: I give up` could come from anyone. What the game itself says has no name.
- **Braces:** give a text or a name to [`translate`](view-functions.md#translate) only in its list of values, never as the text. `{` and `}` in it would be a mistake. The functions that show texts take them as they are, but show the translation of a text that is the same as one of the game.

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

### A color for each player

A part of the kind `messages` can give [each player a color](menus.md#a-color-for-each-player) for their name, from a list called `name_colors`. A script gives them the same one with the same list and the number of the player, which `heard_text` and `players` tell:

```luau
-- The colors of `name_colors` in the menu, in the same order.
local NAMES = {
	vector.create(140, 207, 174),
	vector.create(230, 184, 115),
	vector.create(111, 182, 255),
}

function draw()
	local text, from, name = heard_text(1)
	if text and from then
		start_block("bottom left", 300)
		-- What is left of the number chooses the color. Lists begin at 1 here.
		add_text(name, 14, NAMES[from % #NAMES + 1], "bold")
		add_part("  ")
		add_part(text)
	end
end
```

The server gives everyone their number, and nobody can choose it. So a player has the same color for everybody, in the menu and here, as long as they stay. Two players can share a color: give the list as many as the server has places.

A text is the player's own if its number is [`own_number`](view-functions.md#own_number): `from == own_number()`. So a script can give it another color or box, as [`own`](menus.md#what-others-wrote) does in a menu.

## Blocks of texts

How wide a text becomes depends on the font and the language. So a script hands its texts to a block, and the engine breaks the lines between words and stacks them:

| Function | Does |
|---|---|
| [`start_block`](view-functions.md#start_block) | Starts a block at a place on the screen, with a width |
| [`add_text`](view-functions.md#add_text) | Adds a text below the others |
| [`add_part`](view-functions.md#add_part) | Goes on in the same lines with another size, color or font |
| [`add_box`](view-functions.md#add_box) | Puts a box behind the last text, or behind the whole block if it has none yet |

- **Where it grows:** a block at the top grows down, and one at the bottom grows up. The text that was added last is always the lowest.
- **Too many texts:** with a height, the oldest texts that don't fit are left out whole. A block is never wider or higher than the screen. If even the newest text is higher, its end is cut off.
- **Languages:** lines begin where reading starts: on the right if the first letter of the text is Arabic, or else on the left.
- **Other sides:** the last input of `start_block` is `"middle"` for lines with as much room on both sides, or `"end"` for lines that end where the others start.
- **Below menus:** everything that scripts draw lies below an open menu. [`open_menu`](view-functions.md#open_menu) tells which one it is, so that a script can hide what would show through.
- **Strangers:** each text and part stays one line that the engine breaks. It can't turn what is around it or look like another part.
- **Nothing to show:** texts without letters take no room, and a block without texts has no box.

`draw_text`, `add_text` and `add_part` can name a [font](interface.md#fonts): `bold`, or a file of the project such as `fonts/title.ttf` as `title`.

### A text in the middle of the screen

A block at `middle` with lines in the `middle` is what the end of a game needs: several lines that are never wider than the block, whatever the language and the window. Here the server tells with a [shared value](#what-the-server-shares) that the game is over, and covers the view with [`cover_screen`](script-functions.md#cover_screen):

```luau
function draw()
	if shared_value("game", "over") then
		-- 480 wide, with 12 between the texts, in the middle of the screen.
		start_block("middle", 480, 0, 0, 12, nil, "middle")
		add_text("The river won", 40, nil, "bold")
		add_text("The bridge fell before anyone was over it. Whoever wants to try again finds the ranger's boat at the old mill.", 18, vector.create(200, 200, 200))
	end
end
```

## Sizes of texts and of the window

A block has the width that the script gives it. [`text_width`](view-functions.md#text_width) tells how wide a text is in one line, so that a block can be as wide as its longest text, and [`screen_size`](view-functions.md#screen_size) how large the window is, so that it keeps clear of the crosshair in a small one:

```luau
local LINES = { "Find the three fuses", "Bring them to the train" }

function draw()
	local widest = 0
	for _, line in LINES do
		widest = math.max(widest, text_width(line, 14))
	end
	-- 10 around the texts, and never into the middle of the window.
	local width = screen_size()
	start_block("bottom left", math.min(widest + 20, width / 2 - 40))
	add_box(vector.zero, 0.6, 8, 10)
	for _, line in LINES do
		add_text(line, 14)
	end
end
```

- **The same units:** both tell [units](interface.md), as the widths of boxes and blocks. A text with another size or font has another width, so give `text_width` what the text is drawn with.
- **They change:** with the language, the fonts of the game and the window, which a player can resize at any time. So ask each time in `draw`, and keep nothing.
- **One line:** `text_width` tells what the text takes if no line is broken. A block that is narrower breaks it.
- **Strangers:** `text_width` takes any text, as `add_text` does. Of a very long one, only the first 1024 bytes count.

## Places on the screen

A script names one of seven places: `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` and `bottom right`. Texts and boxes lie at that edge or corner in a window of any size. `right` and `down` move them from there, so -30 for `down` is higher up. Lengths are in [units](interface.md) that are the same on every screen. At least 480 x 270 fit, and [`screen_size`](view-functions.md#screen_size) tells how many there are now. Everything keeps 20 from the edges of the window.

`show_text` on the server uses the same places. Later things cover earlier ones, and files draw in the order of their names.

## Mistakes and limits

The log names the file and the line of a mistake. `compile-map` and `screenshot` read the scripts too. `compile-map` and `check-project` list those that are left out, and [wrong names](scripts.md#mistakes) in the others, such as a property in `shared_value` that no type shares. `compile-map` also warns if an entity of the map has that name, but its type doesn't share the property. The game and the other scripts go on.

A script that makes a mistake while the game plays, or reaches a limit, rests and then goes on. Each rest is twice as long as the last, from a thirtieth of a second up to about a minute, until the script has worked for a minute. What it drew disappears with the second rest. After a limit the script starts from the beginning, so it forgets its variables. After a mistake it keeps them.

A changed script [counts at once](scripts.md#change-a-script-while-you-play), while the game runs.

- **Time:** all view scripts together get 2 milliseconds for a call of each. When these are over, the others wait for the next time and go first there, and what they drew stays. One call can take 4 milliseconds, and so can the part outside `draw` when a script starts again. [Pauses](scripts.md#limits) that the system makes count as little as on the server.
- **Memory:** 4 MB for each script.
- **Files:** 16 in a project.
- **Drawing:** 256 texts, parts, boxes and blocks, and 8192 bytes of text, both in equal parts for all scripts. Together, boxes can fill the screen twice. More are left out.
- **Requests:** 4 in a second for all scripts together. More are left out.
- **Sounds:** 4 new ones each time, and 32 different ones in a game, for all scripts together. When too many sounds play at once, these go first.
- **The log:** 100 lines a minute for all scripts together.

What else a script [can use](scripts.md#what-a-script-can-use) is the same as on the server.

`isotope-editor screenshot` with `--moves` shows what view scripts draw, but only in pictures from the player's own eyes.
