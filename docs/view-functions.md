# Functions for view scripts

What a script in the game of each player can call. [View scripts](view-scripts.md) shows how to use them. This list is made from the code: `UPDATE_DOCS=1 cargo test -p view_scripts` writes it.

The examples are in Luau.

## add_box

`add_box(color?, opacity?, corner?, padding?)`

Puts a box behind the last text of the block. Before the first text, it lies behind the whole block. It is as wide as the block and as high as what is in it.

| Input | Value | Description |
| --- | --- | --- |
| `color` | vector, optional | Black unless given |
| `opacity` | number, optional | From 0 to 1. 0.5 unless given |
| `corner` | number, optional | Radius of its round corners. 0 unless given |
| `padding` | number, optional | From its edges to the text. 6 unless given |

```luau
function draw()
	start_block("top right", 200)
	-- Behind everything.
	add_box(vector.zero, 0.6, 8, 10)
	add_text("Goals", 16, nil, "bold")
	add_text("Find the key", 14)
	-- Only behind the last one.
	add_box(vector.create(217, 153, 51), 1, 4)
end
```

## add_part

`add_part(text, size?, color?, font?)`

Goes on with the last text of the block in the same lines, but looks different. So a bold name can stand in front of what someone wrote.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | As in `add_text` |
| `size` | number, optional | That of the text before it unless given |
| `color` | vector, optional | White unless given |
| `font` | text, optional | `bold`, or the name of a file in the folder `fonts`, without its ending. The normal one unless given, or if the game has no such file |

```luau
function draw()
	local text, from, name = heard_text(1)
	if text and from then
		start_block("bottom left", 300)
		add_text(name, 14, vector.create(255, 220, 0), "bold")
		add_part(" ")
		add_part(text)
	end
end
```

## add_text

`add_text(text, size?, color?, font?, opacity?)`

Adds a text below the others of the block that `start_block` started. Texts of strangers are safe here, however long they are: nothing in them adds a line, changes how other texts look or is a mistake. Shows a translation as `draw_text` does.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | Ends of lines in it become spaces |
| `size` | number, optional | Height of the letters, from 8 to 64. 20 unless given |
| `color` | vector, optional | Red, green and blue from 0 to 255, as in maps. White unless given |
| `font` | text, optional | `bold`, or the name of a file in the folder `fonts`, without its ending. The normal one unless given, or if the game has no such file |
| `opacity` | number, optional | Of the whole text, with its parts and its box, from 0 to 1. It keeps its room at 0. 1 unless given |

```luau
-- Each of the last texts fades out after 5 seconds.
function draw()
	start_block("bottom", 400)
	for place = 5, 1, -1 do
		local text, _, _, _, seconds = heard_text(place)
		if text then
			add_text(text, 16, nil, nil, math.clamp(6 - seconds, 0, 1))
		end
	end
end
```

## draw_box

`draw_box(place, width, height, right?, down?, color?, opacity?, corner?)`

Fills a box on the screen, over what was drawn before.

| Input | Value | Description |
| --- | --- | --- |
| `place` | text | `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right` |
| `width` | number | From 0 |
| `height` | number | From 0 |
| `right` | number, optional | How far to move it to the right from there. 0 unless given |
| `down` | number, optional | How far to move it down. 0 unless given |
| `color` | vector, optional | Red, green and blue from 0 to 255, as in maps. White unless given |
| `opacity` | number, optional | From 0, which can't be seen, to 1, which hides what is behind it. 1 unless given |
| `corner` | number, optional | Radius of its round corners. 0 unless given |

```luau
-- A bar that shows how full the battery of a torch is.
function draw()
	local charge = own_state("charge")
	if charge then
		draw_box("bottom", 124, 14, 0, 0, vector.zero, 0.5)
		draw_box("bottom", 2 * charge, 10, 0, -2, vector.create(217, 153, 51))
	end
end
```

## draw_sprite

`draw_sprite(picture, at, size, height?, color?, alpha?, brightness?, blend?)`

Draws a flat picture in the 3D world that always faces the camera.

| Input | Value | Description |
| --- | --- | --- |
| `picture` | text | Material or texture name: small letters, digits, `-` and `_`, at most 32 |
| `at` | vector | Where its middle is in the world |
| `size` | number | How wide it is in metres, from 0.05 to 100 |
| `height` | number, optional | How tall it is in metres, from 0.05 to 100. The same as `size` unless given |
| `color` | vector, optional | Red, green and blue from 0 to 255, as in maps. White unless given |
| `alpha` | number, optional | How solid it is, from 0 to 1. 1 unless given |
| `brightness` | number, optional | How bright it is, from 0 to 100. 1 unless given |
| `blend` | text, optional | `alpha`, `add` or `multiply`. `alpha` unless given |

```luau
function draw()
	-- A soft additive glow hovering above the player.
	draw_sprite("glow", own_place() + vector.create(0, 0, 2), 0.8, nil, vector.create(255, 220, 160), 0.9, 1.5, "add")
end
```

## draw_text

`draw_text(place, text, right?, down?, size?, color?, font?)`

Writes on the screen, over what was drawn before. Keeps the distance from the edges that the texts of the server have. For longer texts, or several below each other, use `start_block`.

| Input | Value | Description |
| --- | --- | --- |
| `place` | text | `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right` |
| `text` | text | At most 150 bytes in 6 lines |
| `right` | number, optional | How far to move it to the right from there. 0 unless given |
| `down` | number, optional | How far to move it down. 0 unless given |
| `size` | number, optional | Height of the letters, from 8 to 64. 20 unless given |
| `color` | vector, optional | Red, green and blue from 0 to 255, as in maps. White unless given |
| `font` | text, optional | `bold`, or the name of a file in the folder `fonts`, without its ending. The normal one unless given, or if the game has no such file |

```luau
function draw()
	-- Below the crosshair, small and yellow.
	draw_text("middle", "Find the key", 0, 60, 16, vector.create(255, 220, 0))
end
```

## heard_text

`heard_text(place) -> text?, from?, name?, channel?, seconds?`

Reads one of the last texts that a script on the server sent to this player with `send_text`. Strangers can have written the text and the name, so be ready for anything. `add_text` and `add_part` can show all of them. `draw_text` fails for more than 150 bytes, and `translate` for a text with `{` and `}` in it.

| Input | Value | Description |
| --- | --- | --- |
| `place` | number | 1 for the newest, 2 for the one before it, and so on |

| Result | Value | Description |
| --- | --- | --- |
| `text` | text, optional | One line of up to 200 bytes. Nothing if there are not so many |
| `from` | number, optional | The number of who wrote it, who can have left. Nothing if the game said it |
| `name` | text, optional | What they were called. Nothing if the game said it |
| `channel` | text, optional | What the game calls this kind of text, such as `team`. Empty if it has no name |
| `seconds` | number, optional | How long ago it arrived |

```luau
-- The newest text, for 5 seconds.
function draw()
	local text, from, name, channel, seconds = heard_text(1)
	if text and seconds < 5 then
		-- At most 150 bytes, and no half letters.
		if #text > 150 then
			text = text:sub(1, utf8.offset(text, 0, 151) - 1)
		end
		draw_text("bottom left", text, 0, -40, 16)
		if name then
			draw_text("bottom left", name, 0, -60, 16, vector.create(255, 220, 0))
		end
	end
end
```

## is_held

`is_held(action) -> held`

Tells whether this player holds the key of one of the game's own actions, also if that was only for a moment since the last call of `draw`.

| Input | Value | Description |
| --- | --- | --- |
| `action` | text | Its name in the file of the game's controls. It has neither `does` nor `request` there |

| Result | Value | Description |
| --- | --- | --- |
| `held` | yes or no | Whether they do |

```luau
-- Fills a bar as long as the player holds the key.
local since

function draw()
	since = is_held("flare") and (since or time()) or nil
	if since then
		draw_box("bottom", 20 + 40 * (time() - since), 8)
	end
end
```

## is_muted

`is_muted(number) -> muted`

Tells whether this player wants no texts from another one. A menu can change that.

| Input | Value | Description |
| --- | --- | --- |
| `number` | number | As in `players` |

| Result | Value | Description |
| --- | --- | --- |
| `muted` | yes or no | False for someone who has left |

```luau
-- Names everyone whom this player doesn't want to hear.
function draw()
	local down = 0
	for _, number in players() do
		if is_muted(number) then
			draw_text("top left", player_name(number), 0, down, 14)
			down += 18
		end
	end
end
```

## key_of

`key_of(action) -> key?`

Tells which key does something now, to write it on the screen.

| Input | Value | Description |
| --- | --- | --- |
| `action` | text | The name of any action in the file of the game's controls |

| Result | Value | Description |
| --- | --- | --- |
| `key` | text, optional | Such as `G` or `mouse right`, translated. Nothing if it has none |

```luau
function draw()
	local key = key_of("flare")
	if key then
		draw_text("bottom", `Throw a flare: {key}`)
	end
end
```

## log

`log(text)`

Writes a line to the log of this player's game, with the file and the line of the script.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | At most 1024 bytes |

```luau
local calls = 0

function draw()
	calls += 1
	if calls == 1 then
		log("the first call")
	end
end
```

## open_menu

`open_menu() -> name?`

Tells which menu of the game is open. What scripts draw lies below it, so leave out what would disturb there.

| Result | Value | Description |
| --- | --- | --- |
| `name` | text, optional | Of its file, such as `pause` for `menus/pause.toml`. Nothing without one |

```luau
function draw()
	if not open_menu() then
		draw_text("bottom", "Press T to write")
	end
	if open_menu() == "map" then
		draw_text("bottom", "You are here")
	end
end
```

## own_item

`own_item() -> name?`

Tells what this player holds.

| Result | Value | Description |
| --- | --- | --- |
| `name` | text, optional | As in `player_hold` on the server. Nothing with empty hands |

```luau
function draw()
	draw_text("bottom", own_item() or "empty hands")
end
```

## own_number

`own_number() -> number?`

Tells which of the `players` this one is.

| Result | Value | Description |
| --- | --- | --- |
| `number` | number, optional | Nothing until the server has told it |

```luau
function draw()
	local own = own_number()
	if own then
		draw_text("bottom left", player_name(own))
	end
end
```

## own_place

`own_place() -> feet`

Tells where this player is.

| Result | Value | Description |
| --- | --- | --- |
| `feet` | vector | In metres, as in maps |

```luau
function draw()
	draw_text("top left", `{own_place().z // 1} metres up`)
end
```

## own_speed

`own_speed() -> speed`

Tells how fast this player moves, and where to.

| Result | Value | Description |
| --- | --- | --- |
| `speed` | vector | Metres a second |

```luau
function draw()
	draw_text("bottom left", `{vector.magnitude(own_speed()) // 1} m/s`)
end
```

## own_state

`own_state(name) -> value?`

Reads a number that the script of the item in the hand of this player keeps.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | As in `state` of that script |

| Result | Value | Description |
| --- | --- | --- |
| `value` | number, optional | With about 7 digits. Nothing if the item has no number of this name, or the hands are empty |

```luau
-- How long the battery of a torch lasts. Its script begins with `state("charge", 60)`.
function draw()
	local charge = own_state("charge")
	if charge then
		draw_text("bottom", `{charge // 1} seconds of light`)
	end
end
```

## play_sound

`play_sound(name)`

Plays a sound that only this player hears. Only 4 new ones are heard in a step, 32 different ones in a game, and none without its file.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | The file in the folder `sounds`, without its ending |

```luau
local before

function draw()
	local on = own_state("on") == 1
	if on and not before then
		play_sound("hum")
	end
	before = on
end
```

## player_column

`player_column(number, column) -> value?`

Reads what a script on the server puts beside the name of a player with `set_column`, such as points.

| Input | Value | Description |
| --- | --- | --- |
| `number` | number | As in `players` |
| `column` | text | As in `set_column` |

| Result | Value | Description |
| --- | --- | --- |
| `value` | any value, optional | A number, a text, or true or false. Nothing if the player has none, or has left |

```luau
-- Who has the most points, if `set_column(player, "points", 3)` was called on the server.
function draw()
	local best, most = nil, 0
	for _, number in players() do
		local points = player_column(number, "points") or 0
		if points > most then
			best, most = number, points
		end
	end
	if best then
		draw_text("top", player_name(best))
	end
end
```

## player_delay

`player_delay(number) -> seconds?`

Tells how long the connection of a player takes, there and back.

| Input | Value | Description |
| --- | --- | --- |
| `number` | number | As in `players` |

| Result | Value | Description |
| --- | --- | --- |
| `seconds` | number, optional | Nothing until it is known, and for someone who has left |

```luau
function draw()
	local own = own_number()
	local delay = own and player_delay(own)
	if delay and delay > 0.2 then
		draw_text("top right", `Slow connection: {math.round(delay * 1000)} ms`)
	end
end
```

## player_name

`player_name(number) -> name?`

Tells what a player is called. They chose it, so it can be anything.

| Input | Value | Description |
| --- | --- | --- |
| `number` | number | As in `players` |

| Result | Value | Description |
| --- | --- | --- |
| `name` | text, optional | One line of up to 32 bytes. Nothing for someone who has left |

```luau
function draw()
	for i, number in players() do
		draw_text("top left", player_name(number), 0, 18 * i, 14)
	end
end
```

## players

`players() -> numbers`

Lists everyone in the game, also those whom this player can't see. Each has a number, which nobody else gets later.

| Result | Value | Description |
| --- | --- | --- |
| `numbers` | list of numbers | The smallest first |

```luau
function draw()
	draw_text("top right", `{#players()} players`)
end
```

## request

`request(what)`

Asks for something that a button of a menu can do, such as opening a menu, but not join a server. All view scripts together can ask 4 times a second. More is left out.

| Input | Value | Description |
| --- | --- | --- |
| `what` | text | As in menus, such as `open map` or `press flare` |

```luau
-- Opens the menu `score` as long as a round is over.
local is_open = false

function draw()
	local is_over = shown_text("top right") == "3 : 2"
	if is_over ~= is_open then
		request(if is_over then "open score" else "close")
		is_open = is_over
	end
end
```

## screen_size

`screen_size() -> width, height`

Tells how large the window of this player is now, in the units of everything that scripts draw. Texts, boxes and blocks keep 20 from its edges, so a box at `top left` begins at 20 and 20, and the middle of the screen is at half of both. Ask each time, because players change their windows.

| Result | Value | Description |
| --- | --- | --- |
| `width` | number | At least 480 |
| `height` | number | At least 270 |

```luau
-- A bar below the crosshair, which lies lower in a high window.
function draw()
	local width, height = screen_size()
	draw_box("middle", width / 4, 4, 0, height / 8)
end
```

## setting

`setting(name) -> value`

Reads a setting of the engine or of the game, as this player has it.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | Such as `volume` |

| Result | Value | Description |
| --- | --- | --- |
| `value` | any value | A number, a text, or whether it is on |

```luau
-- Larger letters for those who want them.
function draw()
	local size = if setting("large-score") then 40 else 20
	draw_text("top", "3 : 2", 0, 0, size)
end
```

## shared_value

`shared_value(entity, property) -> value?`

Reads a property of an entity, if its type shares it with `share` on the server.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | text | The name of the entity in the map |
| `property` | text | The name of the property |

| Result | Value | Description |
| --- | --- | --- |
| `value` | any value, optional | What the server said last. Nothing before that, and once the entity is gone |

```luau
-- Shows how full the entity `generator` is, whose type calls `share("charge")`.
function draw()
	local charge = shared_value("generator", "charge")
	if charge then
		draw_box("top right", 2 * charge, 10, 0, 40)
	end
end
```

## shown_text

`shown_text(place) -> text?`

Reads what a script on the server keeps on the screen with `show_text`.

| Input | Value | Description |
| --- | --- | --- |
| `place` | text | `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right` |

| Result | Value | Description |
| --- | --- | --- |
| `text` | text, optional | Nothing if the place is empty |

```luau
-- Shows the score of the server again, large.
function draw()
	local score = shown_text("top right")
	if score then
		draw_text("top", score, 0, 40, 48)
	end
end
```

## start_block

`start_block(place, width, right?, down?, gap?, height?, align?)`

Starts a block of texts below each other, which `add_text` adds. The engine breaks their lines between words and stacks them, so a script needs no sizes. A block at the top of the screen grows down, and one at the bottom grows up, so that the newest text is always the lowest. It lies over what was drawn before, and under what is drawn later.

| Input | Value | Description |
| --- | --- | --- |
| `place` | text | `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right` |
| `width` | number | Of the block with its boxes, from 1 |
| `right` | number, optional | How far to move it to the right from there. 0 unless given |
| `down` | number, optional | How far to move it down. 0 unless given |
| `gap` | number, optional | Between two texts. 4 unless given |
| `height` | number, optional | What it can have at most. The oldest texts that don't fit are left out. As high as the screen unless given |
| `align` | text, optional | Where the lines lie in the width: `start`, which is the left side except for languages that are read from the right, `middle` or `end`. `start` unless given |

```luau
function draw()
	-- 260 units wide, and at most 120 high.
	start_block("top left", 260, 0, 40, 6, 120)
	add_text("The bridge is out. Find another way over the river before it gets dark.", 16)
	add_text("The ranger has a boat.", 16)
end
```

## text_width

`text_width(text, size?, font?) -> width`

Tells how wide a text is in one line, as `draw_text`, `add_text` and `add_part` write it: in the language of this player if the game has a translation of the whole text, and with the same font. It depends on the fonts, the language and the window, so ask each time. Strangers can have written the text, so any text works.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | One line. Of a longer one, only the first 1024 bytes count |
| `size` | number, optional | Height of the letters, from 8 to 64. 20 unless given |
| `font` | text, optional | `bold`, or the name of a file in the folder `fonts`, without its ending. The normal one unless given, or if the game has no such file |

| Result | Value | Description |
| --- | --- | --- |
| `width` | number | In units, as the widths of boxes and blocks. 0 for a text without letters |

```luau
-- The name of what the player holds, in a box that is just as wide.
function draw()
	local item = own_item()
	if item then
		local width = text_width(item, 16, "bold")
		draw_box("bottom right", width + 20, 28, 0, 0, vector.zero, 0.6, 6)
		draw_text("bottom right", item, -10, -4, 16, nil, "bold")
	end
end
```

## time

`time() -> seconds`

Tells how long the game has been running on this computer.

| Result | Value | Description |
| --- | --- | --- |
| `seconds` | number | Seconds |

```luau
-- Blinks once a second.
function draw()
	if time() % 1 < 0.5 then
		draw_text("top", "Hurry")
	end
end
```

## translate

`translate(text, values?) -> text`

Returns a text in the language of this player, or as it is if the game has no translation of it. `draw_text` does this by itself for texts without changing parts.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | Such as `{count} of {all} coins` |
| `values` | list, optional | Numbers and texts for its changing parts, in the order that `text` has them in |

| Result | Value | Description |
| --- | --- | --- |
| `text` | text | What to show |

```luau
-- The parts can have another order in the language of the player.
function draw()
	local charge = own_state("charge")
	if charge then
		draw_text("bottom", translate("{item}: {seconds} seconds left", { own_item(), charge // 1 }))
	end
end
```

## was_pressed

`was_pressed(action) -> pressed`

Tells whether this player pressed the key of one of the game's own actions since the last call of `draw`. Holding it down is one press.

| Input | Value | Description |
| --- | --- | --- |
| `action` | text | Its name in the file of the game's controls. It has neither `does` nor `request` there |

| Result | Value | Description |
| --- | --- | --- |
| `pressed` | yes or no | Whether they did |

```luau
-- Says so for two seconds.
local until_then = 0

function draw()
	if was_pressed("flare") then
		until_then = time() + 2
	end
	if time() < until_then then
		draw_text("middle", "Look up", 0, 60)
	end
end
```
