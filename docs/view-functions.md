# Functions for view scripts

What a script in the game of each player can call. [View scripts](view-scripts.md) shows how to use them. This list is made from the code: `UPDATE_DOCS=1 cargo test -p view_scripts` writes it.

The examples are in Luau.

## draw_box

`draw_box(place, width, height, right?, down?, color?, opacity?)`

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

## draw_text

`draw_text(place, text, right?, down?, size?, color?)`

Writes on the screen, over what was drawn before. Keeps the distance from the edges that the texts of the server have.

| Input | Value | Description |
| --- | --- | --- |
| `place` | text | `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right` |
| `text` | text | At most 150 bytes in 6 lines |
| `right` | number, optional | How far to move it to the right from there. 0 unless given |
| `down` | number, optional | How far to move it down. 0 unless given |
| `size` | number, optional | Height of the letters, from 8 to 64. 20 unless given |
| `color` | vector, optional | Red, green and blue from 0 to 255, as in maps. White unless given |

```luau
function draw()
	-- Below the crosshair, small and yellow.
	draw_text("middle", "Find the key", 0, 60, 16, vector.create(255, 220, 0))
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

## own_ammunition

`own_ammunition() -> magazine?, spare?, reloading?`

Tells what is left in the weapon of this player. Everything is nothing without a weapon that needs ammunition.

| Result | Value | Description |
| --- | --- | --- |
| `magazine` | number, optional | Shots until the next reload |
| `spare` | number, optional | Shots beside the magazine |
| `reloading` | yes or no, optional | Whether a reload goes on |

```luau
function draw()
	local magazine, spare, reloading = own_ammunition()
	if reloading then
		draw_text("bottom", "Reloading")
	elseif magazine then
		draw_text("bottom", `{magazine} shots, and {spare} more`)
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

## own_weapon

`own_weapon() -> name?`

Tells which weapon this player has.

| Result | Value | Description |
| --- | --- | --- |
| `name` | text, optional | Nothing without a weapon |

```luau
function draw()
	draw_text("bottom", own_weapon() or "no weapon")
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
