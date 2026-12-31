# Functions for item scripts

What the script of an item can call. [Item scripts](item-scripts.md) shows how to use them. This list is made from the code: `UPDATE_DOCS=1 cargo test -p item_scripts` writes it.

The examples are in Luau. Their project has an action `light`.

## act

`act(action?)`

Lets the player do something that others see, such as waving, on top of how they move. It replaces the last one.

| Input | Value | Description |
| --- | --- | --- |
| `action` | text, optional | One of the actions beside the player's model, not a key. Left out, the last one ends early |

```luau
-- Holds the lantern up while the key is held.
function step(now)
	if pressed("light") then
		act("raise")
	elseif not held("light") then
		act()
	end
end
```

## get

`get(name) -> value`

Reads a number that `state` has declared.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | As in `state` |

| Result | Value | Description |
| --- | --- | --- |
| `value` | number | With about 7 digits |

```luau
state("clicks", 0)

function step(now)
	if pressed("light") then
		set("clicks", get("clicks") + 1)
		if get("clicks") % 10 == 1 then
			play_sound("squeak")
		end
	end
end
```

## held

`held(action) -> held`

Tells whether the player holds the key of an action. Never while they carry something else, and then not until they let go of the key.

| Input | Value | Description |
| --- | --- | --- |
| `action` | text | One of the actions of the project |

| Result | Value | Description |
| --- | --- | --- |
| `held` | yes or no | Whether it is held |

```luau
-- A drill that gets hot while it runs, and cools down.
state("heat", 0)

function step(now)
	if held("light") and get("heat") < 300 then
		set("heat", get("heat") + 2)
	else
		set("heat", math.max(get("heat") - 1, 0))
	end
end
```

## kick

`kick(up, left, seconds)`

Turns the item in the player's own view for a moment. It changes neither the aim nor what others see.

| Input | Value | Description |
| --- | --- | --- |
| `up` | number | Degrees, from -90 to 90 |
| `left` | number | Degrees, from -90 to 90 |
| `seconds` | number | Until it is back, from 0 to 2 |

```luau
function step(now)
	if pressed("light") then
		-- Up and a little to the right, for a quarter of a second.
		kick(4, -1, 0.25)
	end
end
```

## play_sound

`play_sound(sound, distance?)`

Plays a sound where the player is, for everyone near. A script can play 4 in a step.

| Input | Value | Description |
| --- | --- | --- |
| `sound` | text | `click` for the file `sounds/click.wav`. Without the file there is silence |
| `distance` | number, optional | How many metres away it becomes silent, from 0.1 to 1000. 22 unless given |

```luau
function step(now)
	if pressed("light") then
		play_sound("click", 5)
	end
end
```

## pressed

`pressed(action) -> pressed`

Tells whether the player has just begun to hold the key of an action. A key that was held before they took the item doesn't count.

| Input | Value | Description |
| --- | --- | --- |
| `action` | text | One of the actions of the project |

| Result | Value | Description |
| --- | --- | --- |
| `pressed` | yes or no | Only true in the first step of each press |

```luau
-- Uses a key on what is in front of the player, at most twice a second.
state("ready", 0)

function step(now)
	if pressed("light") and now >= get("ready") then
		set("ready", now + 30)
		tell("unlock")
	end
end
```

## set

`set(name, value)`

Changes a number that `state` has declared.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | As in `state` |
| `value` | number | About 7 digits are kept |

```luau
-- Remembers when the key was pressed last.
state("last", 0)

function step(now)
	if pressed("light") then
		set("last", now)
	end
end
```

## state

`state(name, value)`

Declares a number that the engine keeps for each player who holds the item. Only works outside functions, at most 8 times.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | Small letters, digits, `-` and `_`, at most 32 |
| `value` | number | What it is when a player takes the item |

```luau
local FULL = 100

state("charge", FULL)
state("on", 0)

function step(now)
	if held("light") then
		set("charge", FULL)
	end
end
```

## tell

`tell(message, a?, b?, c?, d?, e?, f?, g?, h?)`

Sends a message to the scripts on the server, which decide what happens in the world. Those that have a function `told` get the message, the player and the values. A script can send 8 in a step.

| Input | Value | Description |
| --- | --- | --- |
| `message` | text | A name: small letters, digits, `-` and `_`, at most 32 |
| `a` | any value, optional | Left out, or a number, a vector, yes or no, or a text of at most 64 bytes |
| `b` | any value, optional | Left out, or a number, a vector, yes or no, or a text of at most 64 bytes |
| `c` | any value, optional | Left out, or a number, a vector, yes or no, or a text of at most 64 bytes |
| `d` | any value, optional | Left out, or a number, a vector, yes or no, or a text of at most 64 bytes |
| `e` | any value, optional | Left out, or a number, a vector, yes or no, or a text of at most 64 bytes |
| `f` | any value, optional | Left out, or a number, a vector, yes or no, or a text of at most 64 bytes |
| `g` | any value, optional | Left out, or a number, a vector, yes or no, or a text of at most 64 bytes |
| `h` | any value, optional | Left out, or a number, a vector, yes or no, or a text of at most 64 bytes |

```luau
function step(now)
	if pressed("light") then
		-- Calls told(self, "paint", player, "red", 3) on the server.
		tell("paint", "red", 3)
	end
end
```

## tilt

`tilt(up, left)`

Turns the item in the player's own view, until the script turns it again. `tilt(0, 0)` holds it as usual.

| Input | Value | Description |
| --- | --- | --- |
| `up` | number | Degrees, from -90 to 90 |
| `left` | number | Degrees, from -90 to 90 |

```luau
-- Lowers a map while the key is held.
function step(now)
	if held("light") then
		tilt(-30, 0)
	else
		tilt(0, 0)
	end
end
```
