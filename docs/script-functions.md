# Functions for scripts

What a script on the server can call. [Scripts](scripts.md) shows how to use them. This list is made from the code: `UPDATE_DOCS=1 cargo test -p game_scripts` writes it.

The examples are in Luau. Each one needs a line with `entity_type` first.

## activate

`activate(entity, player?)`

Starts an entity, such as a door. It reacts in this step or the next.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `player` | player, optional | Who is behind it, for the function `user` of that entity |

```luau
function used(self)
	activate(find("gate"), user(self))
end
```

## activate_links

`activate_links(entity, property)`

Starts every entity that a property made with `links` names. It still works in the step in which the entity was removed or shattered.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `property` | text | The name of the property |

```luau
links("target", "What it opens")

function used(self)
	activate_links(self, "target")
end
```

## burst

`burst(place, size, colors?)`

Shows glowing pieces that fly apart from a place and shrink, for less than a second. Everyone sees them, but they touch nothing and make no sound. 64 can be seen at once.

| Input | Value | Description |
| --- | --- | --- |
| `place` | vector | Where in the world it begins |
| `size` | number | How far the pieces fly, in metres, up to 50 |
| `colors` | list of vectors, optional | 1 to 3, from the hottest in the middle to the coldest: red, green and blue from 0 to 255. From light yellow to dark red unless given |

```luau
function used(self)
	-- Fireworks: one as usual, and a green one above.
	burst(place(self), 2)
	burst(place(self) + vector.create(0, 0, 3), 4, { vector.create(200, 255, 200), vector.create(0, 90, 0) })
end
```

## carrier

`carrier(entity) -> player?`

Tells which player carries an entity, such as a crate that they picked up.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `player` | player, optional | Nothing if nobody carries it |

```luau
function used(self)
	local player = carrier(self)
	if player then
		log(`{player_name(player)} carries this`)
	end
end
```

## change_map

`change_map(map, place?)`

Ends this map after this step and starts another. What `keep` keeps goes along, and so does what the player holds if they play alone. Everything else on the new map is new. On a server it changes the map for everyone once it is loaded, which can take seconds. Until then this map goes on, but what `keep` keeps later is lost. If it fails, the game goes on and the server doesn't try this map again.

| Input | Value | Description |
| --- | --- | --- |
| `map` | text | Its file, such as `maps/next.map` |
| `place` | text, optional | The name of an entity on that map. The player appears where its property `place` says, or else on top of its shapes, and goes on looking and moving the same way. At a spawn unless given, and always on a server for several players |

```luau
function used(self)
	change_map("maps/cellar.map", "stairs")
end
```

## choices

`choices(property, names, descriptions?)`

Says which texts a property can have, so that people choose one from a list. A map with another text gets a warning.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | The name of one that `property` has added |
| `names` | text | All of them, separated by spaces |
| `descriptions` | list of texts, optional | What each of them means, in the same order |

```luau
property("pieces", "wood", "What it breaks into")
choices("pieces", "wood glass", { "Splinters and dust", "Sharp and clear shards" })
property("mode", "once", "How often it works")
choices("mode", "once always")
```

## controller

`controller(entity) -> player?`

Tells who controls an entity.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `player` | player, optional | Nothing if nobody does |

```luau
function used(self)
	local player = controller(self)
	if player then
		show_message(`{player_name(player)} sits here`, 2, user(self))
	elseif player_control(assert(user(self)), self) then
		log("sits down")
	end
end
```

## cover_screen

`cover_screen(color, seconds, player?)`

Fades the view to a color, which then stays, as at the end of a game. View scripts and menus draw over it. `flash_screen` with the same color lets the view come back, and another `cover_screen` changes the color. Who joins later has not seen it.

| Input | Value | Description |
| --- | --- | --- |
| `color` | vector | Red, green and blue from 0 to 255, as in maps |
| `seconds` | number | How long it takes until nothing else is seen, up to 60 |
| `player` | player, optional | Who sees it. Everyone unless given |

```luau
function used(self)
	-- The end: everyone's view turns black within 3 seconds and stays so.
	cover_screen(vector.zero, 3)
end
```

## create

`create(type, name?) -> entity`

Adds an entity of any type to the world. It has no shapes, and runs from the next step on.

| Input | Value | Description |
| --- | --- | --- |
| `type` | text | The name of the type |
| `name` | text, optional | Its own name, if it needs one |

| Result | Value | Description |
| --- | --- | --- |
| `entity` | entity | The new one |

```luau
function activated(self)
	local relay = create("relay", "helper")
	set(relay, "target", "gate")
	activate(relay)
end
```

## debug_box

`debug_box(min, max, color?, seconds?)`

Draws the edges of an upright box in the world, as `debug_line` does.

| Input | Value | Description |
| --- | --- | --- |
| `min` | vector | Its lowest corner |
| `max` | vector | Its highest corner |
| `color` | vector, optional | Red, green and blue from 0 to 255. White unless given |
| `seconds` | number, optional | How long it stays, up to 60. Only in this step unless given, which is enough for what `tick` draws each time |

```luau
function tick(self)
	-- Where this script looks for players.
	debug_box(place(self) - vector.one, place(self) + vector.one)
end
```

## debug_label

`debug_label(place, text, color?, seconds?)`

Writes a short text at a place in the world, as `debug_line` draws. Walls don't hide it.

| Input | Value | Description |
| --- | --- | --- |
| `place` | vector | Where its middle is |
| `text` | text | One line. What comes after 64 bytes is cut off |
| `color` | vector, optional | Red, green and blue from 0 to 255. White unless given |
| `seconds` | number, optional | How long it stays, up to 60. Only in this step unless given, which is enough for what `tick` draws each time |

```luau
function used(self)
	-- Readable for two seconds, in green.
	debug_label(place(self), "used", vector.create(0, 255, 0), 2)
end
```

## debug_line

`debug_line(from, to, color?, seconds?)`

Draws a line in the world for whoever develops the game. Only players who may cheat and look at the view `scripts` see it. For all others it does nothing, so it can stay in a finished game.

| Input | Value | Description |
| --- | --- | --- |
| `from` | vector | Where it starts |
| `to` | vector | Where it ends |
| `color` | vector, optional | Red, green and blue from 0 to 255. White unless given |
| `seconds` | number, optional | How long it stays, up to 60. Only in this step unless given, which is enough for what `tick` draws each time |

```luau
function tick(self)
	-- Always from here to the gate.
	debug_line(place(self), place(find("gate")), vector.create(255, 200, 0))
end
```

## debug_sphere

`debug_sphere(center, radius, color?, seconds?)`

Draws a sphere in the world, as `debug_line` does.

| Input | Value | Description |
| --- | --- | --- |
| `center` | vector | Its middle |
| `radius` | number | In metres |
| `color` | vector, optional | Red, green and blue from 0 to 255. White unless given |
| `seconds` | number, optional | How long it stays, up to 60. Only in this step unless given, which is enough for what `tick` draws each time |

```luau
function tick(self)
	-- How far `reach` gets from here.
	debug_sphere(place(self), 5)
end
```

## entity_type

`entity_type(name, description)`

Names the type of entity that this script defines. Comes before the other functions.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | What maps call it |
| `description` | text | What it does |

```luau
entity_type("torch", "Burns until someone uses it")
```

## exists

`exists(entity) -> exists`

Tells whether an entity is still in the world.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `exists` | yes or no | False after it was removed |

```luau
function activated(self)
	local gate = find("gate")
	remove(gate)
	if not exists(gate) then
		log("the gate is gone")
	end
end
```

## find

`find(name) -> entity?`

Finds an entity by its name. If several have it, this is the oldest.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | The name in the map |

| Result | Value | Description |
| --- | --- | --- |
| `entity` | entity, optional | Nothing if there is none |

```luau
function activated(self)
	local gate = find("gate")
	if gate then
		activate(gate)
	end
end
```

## find_all

`find_all(name) -> entities`

Finds every entity with a name, the oldest first. At most 1000.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | The name in the map |

| Result | Value | Description |
| --- | --- | --- |
| `entities` | list of entities | Empty if there are none |

```luau
function activated(self)
	for _, gate in find_all("gate") do
		activate(gate)
	end
end
```

## find_type

`find_type(type) -> entities`

Finds every entity of a type, the oldest first. At most 1000.

| Input | Value | Description |
| --- | --- | --- |
| `type` | text | The name of the type |

| Result | Value | Description |
| --- | --- | --- |
| `entities` | list of entities | Empty if there are none |

```luau
function activated(self)
	for _, door in find_type("door") do
		activate(door)
	end
end
```

## flash_light

`flash_light(carrier, seconds, radius, color?, brightness?, offset?)`

Shows a light for a moment, which fades evenly and casts no shadows. 32 can be seen at once, and then the oldest ends.

| Input | Value | Description |
| --- | --- | --- |
| `carrier` | any value | A place in the world where it stays, or what it moves along with, as for `set_light` |
| `seconds` | number | Until it is dark again, up to 10 |
| `radius` | number | Where its light ends, in metres, from 0.1 to 50 |
| `color` | vector, optional | Red, green and blue from 0 to 255. White unless given |
| `brightness` | number, optional | As for a [`light` of a map](maps.md#light), up to 100. 1 unless given |
| `offset` | vector, optional | How far it is from the eyes of a player, in metres: forward, to the left and up, as they look. For an entity, from the middle of its shapes: along the axes of the map, and turning with them. For anything else, along these axes |

```luau
function used(self)
	-- As bright sparks would.
	local above = place(self) + vector.create(0, 0, 2)
	burst(above, 1)
	flash_light(above, 0.8, 10, vector.create(255, 220, 150), 5)
end
```

## flash_screen

`flash_screen(color, seconds, player?)`

Fills the view with a color, which then fades out. No player sees more than 3 flashes in a second, because that is dangerous for some.

| Input | Value | Description |
| --- | --- | --- |
| `color` | vector | Red, green and blue from 0 to 255, as in maps |
| `seconds` | number | How long it takes to fade out, up to 60 |
| `player` | player, optional | Who sees it. Everyone unless given |

```luau
function used(self)
	-- White for everyone, and red for whoever used it.
	flash_screen(vector.create(255, 255, 255), 2)
	flash_screen(vector.create(255, 0, 0), 0.5, user(self))
end
```

## follow_path

`follow_path(entity, path, speed, distance?, gain?, delay?, faces?, axles?)`

Moves the shapes of an entity along a path, as a `train` goes. They speed up, and slow down in time. From anywhere else they get to the nearest place on the path at once, so the map should put them on it, looking where it leads. The middle of their lowest side follows the path. Call it again for another distance or speed on the way: nothing jerks, unless they have to turn back. With another path, they go on along that just as smoothly if `path_shared` tells a distance, and otherwise get there at once and start anew. They stop if something is in the way. Without a distance they go to the end of the path, or to its start with a negative speed. On a closed path they then go round and round, until another call says where to stop.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One with shapes |
| `path` | text | The name of a path of the map |
| `speed` | number | The fastest they get, in metres per second. Without a distance, a negative one leads back to the start of the path |
| `distance` | number, optional | Where they stop, in metres from the start of the path, as `path_distance` tells it. Unless given, the end of the path that the speed leads to, or never on a closed one |
| `gain` | number, optional | How much faster or slower they get, in metres per second each second. 1 unless given |
| `delay` | number, optional | Seconds until they start, if they stand still. With 0.25, distant players see even the start smoothly |
| `faces` | text, optional | How they turn with the path: `nowhere`, `sides`, or `everywhere`, which is also uphill and downhill and what they do unless given |
| `axles` | number, optional | How far apart the two places are that stay on the path, in metres. Only the middle unless given |

```luau
function used(self)
	-- To the middle of the path and not further, without a jerk.
	follow_path(self, "rails", 2, path_length("rails") / 2, 4)
end
```

## get

`get(entity, property) -> value?`

Reads a property of any entity.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `property` | text | The name of the property |

| Result | Value | Description |
| --- | --- | --- |
| `value` | any value, optional | Nothing for an entity that is not set |

```luau
function activated(self)
	log(`the gate moves {get(find("gate"), "speed")} metres per second`)
end
```

## hide

`hide(entity)`

Hides the shapes of an entity from the end of this step on. Players can't see, touch or use them, and `trace` passes through. The entity itself goes on, and can still be activated and moved.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One with shapes |

```luau
function used(self)
	hide(self)
	set_timer(self, 20)
end

function timer(self)
	show(self)
end
```

## icon

`icon(name)`

Chooses the icon of this type in the editor. One that the editor doesn't know changes nothing.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | Such as `lightbulb` |

```luau
icon("lightbulb")
```

## is_held

`is_held(player, action) -> held`

Tells whether a player holds the key of one of the game's own actions, also if that was only for a moment since the last step.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `action` | text | Its name in the file of the game's controls. It has neither `does` nor `request` there |

| Result | Value | Description |
| --- | --- | --- |
| `held` | yes or no | Whether they do |

```luau
state("steps", 0, "For how many steps anyone has held the key")

function tick(self)
	for _, player in players() do
		if is_held(player, "flare") then
			set(self, "steps", get(self, "steps") + 1)
		end
	end
end
```

## is_hidden

`is_hidden(entity) -> hidden`

Tells whether a script has hidden an entity.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One with shapes |

| Result | Value | Description |
| --- | --- | --- |
| `hidden` | yes or no | False from `show` on, even while a player is still in the way |

```luau
-- A barrier that is there or not.
function activated(self)
	if is_hidden(self) then
		show(self)
	else
		hide(self)
	end
end
```

## is_playing

`is_playing(player) -> is_playing`

Tells whether a player is still there. The other functions fail for one who has left.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `is_playing` | yes or no | False for good after they left |

```luau
local first

function used(self)
	first = first or user(self)
end

function tick(self)
	if first and not is_playing(first) then
		log("the first visitor has left")
		first = nil
	end
end
```

## keep

`keep(name, value?)`

Keeps a value for the whole game: on the next maps, and in saved games. All scripts share these values, up to 256.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | Up to 32 small letters, digits, `-` and `_` |
| `value` | any value, optional | A number, a vector, true or false, or a text of up to 256 bytes. Forgets the name unless given |

```luau
function used(self)
	keep("coins", (kept("coins") or 0) + 1)
	keep("last-coin", place(self))
end
```

## kept

`kept(name) -> value?`

Tells a value that `keep` has kept, on this map or an earlier one.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | Up to 32 small letters, digits, `-` and `_` |

| Result | Value | Description |
| --- | --- | --- |
| `value` | any value, optional | Nothing if there is none |

```luau
function activated(self)
	if kept("has-key") then
		activate(find("gate"))
	else
		log("the gate stays closed")
	end
end
```

## launch

`launch(model, from, speed, seconds?, bounces?, falls?, player?, owner?) -> flight`

Lets something fly, such as a ball or a paper plane. The first thing that it hits ends its flight, unless it bounces, and it ends after a minute at the latest. What it does besides is up to its owner. 64 can fly at once, and then the oldest ends.

| Input | Value | Description |
| --- | --- | --- |
| `model` | text | `ball` for the model `models/ball.glb`: small letters, digits, `-` and `_`, at most 32. Its front, -Y, points where it flies |
| `from` | vector | Where it starts, outside all shapes |
| `speed` | vector | In metres per second, at most 200 in all |
| `seconds` | number, optional | When its flight ends by itself. After a minute unless given |
| `bounces` | yes or no, optional | It bounces off whatever it hits, and comes to rest. No unless given |
| `falls` | yes or no, optional | Yes unless given |
| `player` | player, optional | Whom it passes through for the first quarter of a second, because they launch it |
| `owner` | entity, optional | Whose script hears of it, with `flight_hit` and `flight_ended` |

| Result | Value | Description |
| --- | --- | --- |
| `flight` | number | Its number, which `flight_hit` and `flight_ended` get. No other flight has it |

```luau
function used(self)
	local player = user(self)
	if player then
		-- A ball that bounces for half a second.
		local _, eyes = player_place(player)
		local speed = player_speed(player) + player_look(player) * 12
		launch("ball", eyes, speed, 0.5, true, true, player, self)
	end
end

function flight_hit(self, flight, place, entity, player)
	play_sound("bounce", place)
end

function flight_ended(self, flight, place)
	play_sound("pop", place)
end
```

## links

`links(property, description)`

Adds a property with the names of entities that this one activates.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | Its name |
| `description` | text | What it is for |

```luau
links("target", "What it opens")

function activated(self)
	log(`it opens {get(self, "target")}`)
end
```

## load_game

`load_game(name?)`

Goes on from a saved game after this step, for example when the player has died. Only for someone who plays alone. If there is no such game, nothing happens.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text, optional | The newest unless given |

```luau
-- Whoever uses it goes on from the last saved game.
function used(self)
	load_game()
end
```

## log

`log(text)`

Writes a line to the log of the server, for whoever makes the game. The log also names the file and the line of the script.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | What to write |

```luau
function used(self)
	log("someone used it")
end
```

## means

`means(property, meaning)`

Says what a property stands for, so that people can choose it in a better way than by writing it.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | The name of one that `property` has added |
| `meaning` | text | For a text: `material`, `sound`, `music`, `model`, `path` for a path of the map, or `action` for an action of the game's own, by its name in the controls. For a vector: `color` with red, green and blue from 0 to 255, `place` for one in the map, or `way` for one from the entity to somewhere else. For a number: `facing`, a direction in degrees |

```luau
property("way", vector.create(0, 0, 2), "Where it goes")
means("way", "way")
property("sound", "click", "What it plays")
means("sound", "sound")
```

## move_to

`move_to(entity, offset, speed?, delay?)`

Moves the shapes of an entity in a straight line. They stop if something is in the way. Without a speed they are there at the end of this step, without a sound and without pushing or carrying anyone. If a player is in that place, they stay hidden until it is free.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `offset` | vector | In metres from where the map puts them |
| `speed` | number, optional | Metres per second. At once unless given |
| `delay` | number, optional | Seconds until they start. With 0.25, distant players see even the start smoothly |

```luau
function used(self)
	-- Below the floor at once, and up from there.
	move_to(self, vector.create(0, 0, -2))
	move_to(self, vector.zero, 4)
end
```

## name

`name(entity) -> name`

Tells the name of an entity.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `name` | text | Empty if it has none |

```luau
function activated(self)
	log(`this is {name(self)}`)
end
```

## needs_shapes

`needs_shapes()`

Says that this type does nothing without shapes in the map, so that a map without them gets a warning.

```luau
needs_shapes()

function used(self)
	move_to(self, vector.create(0, 0, 1), 2)
end
```

## offset

`offset(entity) -> offset`

Tells how far the shapes of an entity are from where the map puts them.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `offset` | vector | In metres |

```luau
function used(self)
	-- Half a metre higher each time.
	move_to(self, offset(self) + vector.create(0, 0, 0.5), 2)
end
```

## path_closed

`path_closed(path) -> closed`

Tells whether a path of the map is closed: its end leads on to its start, so what follows it can go round and round.

| Input | Value | Description |
| --- | --- | --- |
| `path` | text | The name of a path of the map |

| Result | Value | Description |
| --- | --- | --- |
| `closed` | yes or no | False for one with two ends |

```luau
function activated(self)
	-- Only on a closed one, `follow_path` can go on for ever.
	log(`the rails are closed: {path_closed("rails")}`)
end
```

## path_distance

`path_distance(entity, path) -> distance`

Tells how far along a path the shapes of an entity are. Each round counts while they follow a closed one. If they don't follow it, this is the nearest distance to them.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One with shapes |
| `path` | text | The name of a path of the map |

| Result | Value | Description |
| --- | --- | --- |
| `distance` | number | In metres |

```luau
function used(self)
	-- Two metres further, wherever it is.
	follow_path(self, "rails", 9, path_distance(self, "rails") + 2, 20)
end
```

## path_length

`path_length(path) -> length`

Tells how long a path of the map is.

| Input | Value | Description |
| --- | --- | --- |
| `path` | text | The name of a path of the map |

| Result | Value | Description |
| --- | --- | --- |
| `length` | number | In metres |

```luau
function activated(self)
	log(`the rails are {path_length("rails") // 1} metres long`)
end
```

## path_nearest

`path_nearest(path, place) -> distance`

Tells how far from its start a path is nearest to a place.

| Input | Value | Description |
| --- | --- | --- |
| `path` | text | The name of a path of the map |
| `place` | vector | In the map |

| Result | Value | Description |
| --- | --- | --- |
| `distance` | number | In metres |

```luau
function activated(self)
	local distance = path_nearest("rails", place(self))
	log(`it is {distance // 1} metres from the start of the rails`)
end
```

## path_place

`path_place(path, distance) -> place, direction`

Tells which place on a path is this far from its start, and where the path leads there. An open path stops at its ends, and a closed one goes on and on.

| Input | Value | Description |
| --- | --- | --- |
| `path` | text | The name of a path of the map |
| `distance` | number | In metres |

| Result | Value | Description |
| --- | --- | --- |
| `place` | vector | In the map |
| `direction` | vector | With a length of 1 |

```luau
function activated(self)
	-- Something without shapes can follow a path too, step by step.
	local place, direction = path_place("rails", 1)
	log(`one metre along the rails is {place}, and they lead to {direction}`)
end
```

## path_shared

`path_shared(entity, path) -> distance?`

Tells how far along another path the shapes of an entity are, if `follow_path` can lead them on along it now without a jerk. That is so if both paths are the same, and lead the same way, everywhere between the first and the last of them and of all that follow them. So a train with wagons can take another track before the two part.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One that follows a path |
| `path` | text | The name of a path of the map |

| Result | Value | Description |
| --- | --- | --- |
| `distance` | number, optional | In metres. Nothing if they can't change now |

```luau
function used(self)
	follow_path(self, "rails", 9, nil, 20)
	set_timer(self, 0.1)
end

function timer(self)
	-- On to the other track, if all of it is still before the points.
	if path_shared(self, "siding") then
		follow_path(self, "siding", 9, nil, 20)
	end
end
```

## path_speed

`path_speed(entity) -> speed`

Tells how fast the shapes of an entity go along the path that they follow now, also while they speed up or brake.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One with shapes |

| Result | Value | Description |
| --- | --- | --- |
| `speed` | number | In metres per second. Negative on the way to the start of the path, and 0 if they stand or follow no path |

```luau
function used(self)
	follow_path(self, "rails", 2, nil, 4)
	set_timer(self, 0.75)
end

function timer(self)
	log(`it goes at {math.round(path_speed(self))} metres per second`)
end
```

## place

`place(entity) -> place`

Tells where an entity with shapes is in the world.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `place` | vector | The middle of the box around its shapes, wherever they have moved |

```luau
function activated(self)
	local way = place(find("gate")) - place(self)
	log(`the gate is {vector.magnitude(way) // 1} metres away`)
end
```

## place_mark

`place_mark(picture, at, surface, size?, entity?, turn?)`

Places a flat picture on a surface for every player to see, cut at its edges. If the surface has a material surface name such as `metal`, the client first tries `<picture>_<surface>` and otherwise uses `<picture>`. All scripts together can place 32 in a step.

| Input | Value | Description |
| --- | --- | --- |
| `picture` | text | Material or texture name, such as `scorch` or `spray`: small letters, digits, `-` and `_`, at most 32 |
| `at` | vector | Where on the surface to place it |
| `surface` | vector | Straight out of the surface, as from `trace` |
| `size` | number, optional | Width and height in metres, from 0.02 to 20. 0.3 unless given |
| `entity` | entity, optional | Entity with shapes that the mark moves with, as from `trace` |
| `turn` | number, optional | Turns the mark around `surface`, in degrees. 0 unless given |

```luau
function used(self)
	-- Leaves a mark on the surface above this entity, and one that moves with it.
	place_mark("scorch", place(self) + vector.create(0, 0, 1), vector.create(0, 0, 1), 0.5)
	place_mark("badge", place(self), vector.create(1, 0, 0), 0.4, self, 90)
end
```

## play_sound

`play_sound(sound, at, distance?, material?)`

Plays a sound of the project once, for every player near it. All scripts together can start 8 in a step, and more are left out.

| Input | Value | Description |
| --- | --- | --- |
| `sound` | text | `alarm` for the file `sounds/alarm.wav`: small letters, digits, `-` and `_`, at most 32. Without the file there is silence |
| `at` | any value | A place in the world, or an entity with shapes, for where it is now |
| `distance` | number, optional | How many metres away it becomes silent, up to 1000. 22 unless given |
| `material` | text, optional | What it is heard on, as `trace` returns it: if the project has [another sound](materials.md#surfaces-for-sounds-and-effects) for that, it plays instead |

```luau
function used(self)
	play_sound("bell", self)
	-- The whole map hears this one.
	play_sound("thunder", vector.create(0, 0, 50), 1000)
end
```

## player_animate

`player_animate(player, action?)`

Lets a player do something that others see, such as waving, on top of how they move. It replaces the last one.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `action` | text, optional | One of the actions in the text file beside the model of the players. Nothing ends the last one |

```luau
function used(self)
	local player = user(self)
	if player then
		player_animate(player, "reach")
	end
end
```

## player_carries

`player_carries(player) -> entity?`

Tells which entity a player carries. What they hold as an item, from `player_hold`, does not count.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `entity` | entity, optional | Nothing if they carry none |

```luau
function used(self)
	local player = user(self)
	if player and player_carries(player) == self then
		log("they have it in their hands")
	end
end
```

## player_control

`player_control(player, entity?, camera?, direction?, aside?, upward?) -> controls`

Lets a player control an entity instead of themselves, such as a camera or a crane, until they leave, the entity is gone or a script ends it. They stand still meanwhile and hold nothing that reacts to keys. What the entity does is up to its script, with `player_look`, `player_wish`, `is_held` and `was_pressed`. The use key reaches the entity as `used`, wherever the player looks, even if the map says `use false`. Calling this again for the same entity only changes their view.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `entity` | entity, optional | What they control, instead of what they did before. Nothing ends it |
| `camera` | vector, optional | The place from where they see, which then moves and turns with the entity. The direction stays up to them. At the end, they look where they did before. Unless given, they see as always |
| `direction` | vector, optional | Where they look at first, and the middle of what the next two allow. As before unless given |
| `aside` | number, optional | How far they can look to each side of it, in degrees. All around unless given |
| `upward` | number, optional | The same up and down. As far as always unless given |

| Result | Value | Description |
| --- | --- | --- |
| `controls` | yes or no | Whether they control it now. False if someone else does, and then nothing changes |

```luau
-- A camera that a player looks through, until they press the use key again.
function used(self)
	local player = user(self)
	if not player then
		return
	elseif player_controls(player) == self then
		player_control(player)
	else
		local facing = vector.create(0, -1, 0)
		local lens = place(self) + facing
		if player_control(player, self, lens, facing, 60, 30) then
			log("looks through the camera")
		end
	end
end
```

## player_controls

`player_controls(player) -> entity?`

Tells what a player controls.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `entity` | entity, optional | As in `player_control`. Nothing if they control only themselves |

```luau
function used(self)
	local player = user(self)
	if player and not player_controls(player) then
		player_control(player, self)
		if player_controls(player) == self then
			log("has the controls")
		end
	end
end
```

## player_delay

`player_delay(player) -> seconds`

Tells how long the connection of a player takes, there and back.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `seconds` | number | Until the server hears what they did about what it told them |

```luau
function activated(self)
	for _, player in players() do
		if player_delay(player) > 0.2 then
			log("someone has a slow connection")
		end
	end
end
```

## player_fall

`player_fall(player, push?, at?) -> fell`

Lets a player go limp, so that their body falls and rolls like a thing, or pushes one who has fallen already. Their keys don't move them then, and they are in nobody's way, until `player_rise` or `teleport` lets them stand again. When that happens, and what it means, is up to the game. 1024 pushes count in a step.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `push` | vector, optional | Speed on top of their own, in metres per second, at most 1000 in all. None unless given. No part gets faster than 40 |
| `at` | vector, optional | Only the part of the body nearest to this place gets the push, like a blow. All parts unless given |

| Result | Value | Description |
| --- | --- | --- |
| `fell` | yes or no | False if the game has no module that lets bodies fall. If their model has no parts that could fall, they stand again in the next step |

```luau
-- Whoever uses this gets a blow to the legs.
function used(self)
	local player = user(self)
	if player then
		local feet = player_place(player)
		if player_fall(player, player_look(player) * -6, feet) then
			set_timer(self, 0.2)
		end
	end
end

function timer(self)
	-- They stand up as soon as there is room.
	local player = user(self)
	if player and player_fallen(player) and not player_rise(player) then
		set_timer(self, 0.2)
	end
end
```

## player_fallen

`player_fallen(player) -> place?`

Tells whether a player has fallen, and where they lie.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `place` | vector, optional | The middle of their body. Nothing while they stand |

```luau
function used(self)
	local player = user(self)
	if player and not player_fallen(player) then
		player_fall(player)
		local middle = player_fallen(player)
		if middle then
			log(`falls from {middle.z // 0.01} centimetres`)
		end
	end
end
```

## player_hold

`player_hold(player, item?)`

Puts something into the hand of a player, where others see it, instead of what was there. If the item has a [script of its own](item-scripts.md), that begins with its first values, also when the player already held the same one.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `item` | text, optional | `wrench` for the model `models/wrench.glb`: small letters, digits, `-` and `_`, at most 32. Nothing takes it away |

```luau
function used(self)
	local player = user(self)
	if player then
		player_hold(player, "wrench")
		log(`now they have a {player_holds(player)}`)
	end
end
```

## player_holds

`player_holds(player) -> item?`

Tells what a player holds.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `item` | text, optional | As in `player_hold` |

```luau
function used(self)
	local player = user(self)
	if player then
		player_hold(player, "key")
		if player_holds(player) == "key" then
			log("the door opens")
		end
	end
end
```

## player_leave_body

`player_leave_body(player, seconds, push?, at?) -> left`

Leaves a limp body behind that looks as the player does now. It belongs to nobody, and nothing happens to the player. When to do that, and what the body means, is up to the game. 16 can lie around at once, and then the oldest goes.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `seconds` | number | When it goes, from 0 to 600 |
| `push` | vector, optional | As in `player_fall` |
| `at` | vector, optional | Only the part of the body nearest to this place gets the push, like a blow. All parts unless given |

| Result | Value | Description |
| --- | --- | --- |
| `left` | yes or no | False if the game has no module that lets bodies fall. If the model of the player has no parts that could fall, no body appears |

```luau
-- They start again somewhere else, and their body stays here for a while.
function used(self)
	local player = user(self)
	if player then
		player_leave_body(player, 20)
		teleport(player, vector.create(0, -6, 0))
	end
end
```

## player_let_go

`player_let_go(player) -> entity?`

Takes what a player carries out of their hands, without throwing it. It is then where they held it, and goes on from there as its type decides: a `pushable` falls. They can pick it up again at once, so when they may is up to the game.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `entity` | entity, optional | What they carried. Nothing if they carried none |

```luau
function activated(self)
	-- Nobody takes anything along from here.
	for _, player in players() do
		if player_let_go(player) then
			log(`{player_name(player)} let go`)
		end
	end
end
```

## player_look

`player_look(player) -> direction`

Tells where a player looks.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `direction` | vector | From their eyes, with a length of 1 |

```luau
function tick(self)
	for _, player in players() do
		local _, eyes = player_place(player)
		local way = vector.normalize(place(self) - eyes)
		if vector.dot(player_look(player), way) > 0.95 then
			log("someone looks here")
		end
	end
end
```

## player_name

`player_name(player) -> name`

Tells what a player is called. Two players never have the same name at a time, but names can look alike, and everyone can choose any. So never decide by a name who may do something.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `name` | text | One line of up to 32 bytes |

```luau
function used(self)
	local player = user(self)
	if player then
		-- Nobody reads it without a view script or a menu that shows it.
		send_text(`{player_name(player)} has found the way out`)
	end
end
```

## player_place

`player_place(player) -> feet, eyes`

Tells where a player is.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `feet` | vector | The middle between their feet |
| `eyes` | vector | Lower while they duck |

```luau
function used(self)
	local player = user(self)
	if player then
		local feet, eyes = player_place(player)
		log(`feet at {feet.z // 1}, eyes at {eyes.z // 1}`)
	end
end
```

## player_rise

`player_rise(player) -> stands`

Lets a player who has fallen stand up at once, at the nearest place with room, at most a metre from the middle of their body. Without room, nothing happens, and the script can try again in a later step. Nobody stands up by themselves: when they do is up to the game.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `stands` | yes or no | False if there is no room, or if they have not fallen |

```luau
-- Helps everyone near it back to their feet.
function used(self)
	for _, player in players() do
		local spot = player_fallen(player)
		if spot and vector.magnitude(spot - place(self)) < 3 and not player_rise(player) then
			show_message("There is no room to stand up", 2, player)
		end
	end
end
```

## player_speed

`player_speed(player) -> speed`

Tells how fast a player moves, and where to.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `speed` | vector | In metres per second. Without that of a lift under them |

```luau
function used(self)
	local player = user(self)
	if player and vector.magnitude(player_speed(player)) > 5 then
		log("someone used it while running")
	end
end
```

## player_trace

`player_trace(player, direction, distance) -> place?, surface?, entity?, player?, part?, material?`

Follows a straight line from the eyes of a player to the first thing it hits, as `trace` does. But the other players are where this player saw them, up to half a second ago, because it takes time until news get to a player and back. So it hits whom they aimed at. It never hits the player themselves.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | From whose eyes |
| `direction` | vector | Where to, with any length but 0, such as from `player_look` |
| `distance` | number | How far in metres, more than 0 and up to 1000 |

| Result | Value | Description |
| --- | --- | --- |
| `place` | vector, optional | Where it hits. Nothing if it gets to its end |
| `surface` | vector, optional | Straight out of the surface, with a length of 1. For a player, back along the line |
| `entity` | entity, optional | Whose shapes it hits, if they have one |
| `player` | player, optional | Whom it hits |
| `part` | text, optional | What of the player's body: `head`, `chest`, `stomach`, `arms` or `legs` |
| `material` | text, optional | What the map calls the texture or material there. Nothing for players and models |

```luau
function used(self)
	-- What the player points at, if it is close.
	local player = user(self)
	if player then
		local hit, surface, entity, other, part, material =
			player_trace(player, player_look(player), 3)
		if other then
			show_message(`You can reach their {part}`, 2, player)
		elseif entity == self then
			show_message("You can reach it", 2, player)
		elseif hit then
			-- As the map calls it, such as `bricks`.
			play_sound("knock", hit, 10, material)
		end
	end
end
```

## player_water

`player_water(player) -> feet, eyes, liquid?`

Tells how deep a player is in water, slime or lava.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `feet` | number | How many metres the surface is above their feet. 0 for someone who is not in it |
| `eyes` | number | How many metres it is above their eyes. 0 for someone who can breathe |
| `liquid` | text, optional | `water`, `slime` or `lava`. Nothing for someone who is not in any |

```luau
function tick(self)
	for _, player in players() do
		local feet, eyes, liquid = player_water(player)
		if liquid == "slime" and eyes == 0 then
			log(`{feet} metres deep, and can breathe`)
		end
	end
end
```

## player_wish

`player_wish(player) -> forward, right`

Tells where a player wants to go with their keys, also while they can't.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `forward` | number | 1 at full speed where they look, seen from above, and -1 back |
| `right` | number | The same to the right |

```luau
-- A crane that the keys for walking move.
function used(self)
	player_control(assert(user(self)), self)
end

function tick(self)
	local player = controller(self)
	if player then
		local forward, right = player_wish(player)
		log(`wants {forward} ahead and {right} aside`)
		move_to(self, offset(self) + vector.create(right, forward, 0), 2)
	end
end
```

## players

`players(near?, distance?) -> players`

Lists everyone who plays, or only those near a place.

| Input | Value | Description |
| --- | --- | --- |
| `near` | vector, optional | A place in the world. The list then begins with whoever is closest to it |
| `distance` | number, optional | How close their body has to be to `near`, in metres. Any distance unless given |

| Result | Value | Description |
| --- | --- | --- |
| `players` | list of players | Empty if there are none |

```luau
function activated(self)
	local near = players(place(self), 3)
	log(`{#near} of {#players()} players are here`)
end
```

## property

`property(property, default?, description)`

Adds a property that maps can set.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | Its name |
| `default` | any value, optional | What it is at first, which also decides its kind. Nothing for an entity |
| `description` | text | What it is for |

```luau
property("power", 60, "How bright it is, in watts")

function activated(self)
	log(`it has {get(self, "power")} watts`)
end
```

## push

`push(player, speed)`

Gives a player more speed at the end of this step, on top of their own. On the ground it wears off within a second. To lift them off the ground takes more than 4.6 upwards. If they have fallen, all parts of their body get it.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `speed` | vector | In metres per second |

```luau
function used(self)
	local player = user(self)
	if player then
		push(player, vector.create(0, 0, 8))
	end
end
```

## put_on_path

`put_on_path(entity, path, distance, faces?, axles?)`

Puts the shapes of an entity on a path at once, this far from its start, where they stand still. All that follow them come along, as far behind as before. Nobody is carried there or pushed: whoever rides stays where they are, and shapes wait to appear where a player is inside them. `arrived` is not called.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One with shapes |
| `path` | text | The name of a path of the map |
| `distance` | number | In metres from the start of the path, as `path_distance` tells it. On an open path, the nearest one where all of them have room |
| `faces` | text, optional | As for `follow_path` |
| `axles` | number, optional | As for `follow_path` |

```luau
function used(self)
	-- Two metres along the rails at once, for example to begin a round anew.
	put_on_path(self, "rails", 2)
end
```

## random

`random(low, high) -> number`

Picks a random number.

| Input | Value | Description |
| --- | --- | --- |
| `low` | number | The smallest it can be |
| `high` | number | It stays below this |

| Result | Value | Description |
| --- | --- | --- |
| `number` | number | Usually not a whole one |

```luau
function activated(self)
	set_timer(self, random(0.1, 0.5))
end

function timer(self)
	log("nobody knows when")
end
```

## range

`range(property, low?, high?)`

Says which numbers make sense for a property, or for each part of a vector. A map can still have others, so the script has to cope with them.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | The name of one that `property` has added |
| `low` | number, optional | The smallest. Any unless given |
| `high` | number, optional | The largest. Any unless given |

```luau
property("speed", 4, "How fast it goes")
range("speed", 0, 36)
property("weight", 10, "How heavy it is")
range("weight", 0.1)
```

## reach

`reach(place, radius) -> entities, entity_shares, players, player_shares`

Finds the players and entities near a place that nothing hides, the nearest first. All scripts together can follow 1024 lines in a step to find out what is hidden, 1 to 4 for most bodies, and then nothing else is found.

| Input | Value | Description |
| --- | --- | --- |
| `place` | any value | A place in the world, or an entity with shapes, for the middle of where it is now. Its own shapes then hide nothing |
| `radius` | number | How close the nearest part of their body has to be, in metres, up to 50 |

| Result | Value | Description |
| --- | --- | --- |
| `entities` | list of entities | Those with shapes, at most 1000. Also the one given as `place` |
| `entity_shares` | list of numbers | One for each of them: from 1 right at the place to 0 at the radius |
| `players` | list of players | At most 1000 |
| `player_shares` | list of numbers | One for each of them |

```luau
function used(self)
	-- A gust pushes everyone near, more the closer they are.
	local _, _, near, shares = reach(self, 5)
	for i, player in near do
		push(player, vector.create(0, 0, 8 * shares[i]))
	end
	log(`it lifted {#near}`)
end
```

## remove

`remove(entity)`

Takes an entity and its shapes out of the world.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

```luau
function used(self)
	remove(self)
end
```

## riders

`riders(entity) -> players`

Lists the players who stand on the shapes of an entity.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One with shapes |

| Result | Value | Description |
| --- | --- | --- |
| `players` | list of players | Empty if there are none |

```luau
-- A plate that a player keeps down by standing on it.
function stepped_on(self, player)
	log(`{#riders(self)} on it`)
	move_to(self, vector.create(0, 0, -0.1), 1)
	set_timer(self, 0.5)
end

function timer(self)
	if #riders(self) > 0 then
		set_timer(self, 0.5)
	else
		move_to(self, vector.zero, 1)
	end
end
```

## save_game

`save_game(name)`

Saves the game after this step, instead of what was saved under the same name. Only for someone who plays alone. On a server for several players it does nothing.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | The game chooses it, such as `quick` |

```luau
-- A checkpoint, which works once.
state("reached", false, "Whether someone was here")

function touched(self, player)
	if not get(self, "reached") then
		set(self, "reached", true)
		save_game("checkpoint")
	end
end

function used(self)
	save_game("by-hand")
end
```

## send_text

`send_text(text, from?, to?, channel?)`

Sends a line to players, such as one that a script heard of with `said`. The view scripts and menus of the game show it, and without them nobody sees it. 256 can be sent in a step, and more are left out.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | One line. What comes after 200 bytes is cut off, and nothing is sent if there is nothing to read in it |
| `from` | player, optional | Who wrote it. Nothing if the game itself says it. From someone who has left, nothing is sent |
| `to` | any value, optional | A player or a list of players. Those who have left are skipped, and an empty list is nobody. Whoever wrote the text only gets it if they are in it. Everyone unless given |
| `channel` | text, optional | What the game calls this kind of text, such as `team`: up to 32 small letters, digits, `-` and `_`. None unless given |

```luau
-- Players only hear those who are at most 20 metres away.
function said(self, player, channel, text)
	if is_playing(player) then
		local near = players((player_place(player)), 20)
		send_text(text, player, near)
	end
end
```

## server_rule

`server_rule(name) -> value?`

Tells what the owner of the server chose for a rule of the game, in the settings of the server under `[rules]`. The game gives each rule its name and its meaning. Nothing if the owner didn't set it, and always for someone who plays alone, so add the usual value with `or`. For a rule that can be `false`, compare with `nil` instead.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | Up to 32 small letters, digits, `-` and `_` |

| Result | Value | Description |
| --- | --- | --- |
| `value` | any value, optional | A number, true or false, or a text |

```luau
function activated(self)
	local minutes = server_rule("round-minutes") or 10
	set_timer(self, minutes * 60)
	log(`the round takes {minutes} minutes`)
end

function timer(self)
	log("the round is over")
end
```

## set

`set(entity, property, value?)`

Changes a property of any entity. It keeps its kind. Only the script of a type can change what it added with `state`. For the state of another type, `tell` a message that its script hears with `told`, or make it a `property` there.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `property` | text | The name of the property |
| `value` | any value, optional | Nothing for no entity |

```luau
function activated(self)
	set(find("gate"), "speed", 5)
end
```

## set_column

`set_column(player, column, value?)`

Puts a value beside the name of a player in lists of players, such as points. The game of everyone is told it, also of those who can't see the player. It ends when the player leaves, and a saved game does not keep it.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `column` | text | What view scripts and menus call it: up to 32 small letters, digits, `-` and `_`. A player can have 8 |
| `value` | any value, optional | A number, true or false, or a text of up to 32 bytes. Nothing takes it away |

```luau
-- Goals of each player.
local goals = {}

function touched(self, player)
	goals[player] = (goals[player] or 0) + 1
end

function tick(self)
	for _, player in players() do
		set_column(player, "goals", goals[player] or 0)
	end
end
```

## set_light

`set_light(carrier, radius, color?, brightness?, angle?, direction?, offset?)`

Gives something a light that moves along with it, until `take_light` or until it is gone. Each has one at most, so this replaces the last one. It casts no shadows. 64 can shine at once, counting each `moving_light` of the map, and one more is a mistake. Setting the same one again changes nothing.

| Input | Value | Description |
| --- | --- | --- |
| `carrier` | any value | A player, an entity with shapes, or the number of a flight from `launch` |
| `radius` | number | Where its light ends, in metres, from 0.1 to 50 |
| `color` | vector, optional | Red, green and blue from 0 to 255. White unless given |
| `brightness` | number, optional | As for a [`light` of a map](maps.md#light), up to 100. 1 unless given |
| `angle` | number, optional | Makes it a spotlight, this wide from edge to edge: 1 to 170 degrees. It shines all around unless given |
| `direction` | vector, optional | Where a spotlight points, with the axes of `offset`. Along the first one unless given, which for a player is where they look |
| `offset` | vector, optional | How far it is from the eyes of a player, in metres: forward, to the left and up, as they look. For an entity, from the middle of its shapes: along the axes of the map, and turning with them. For anything else, along these axes |

```luau
function tick(self)
	for _, player in players() do
		if was_pressed(player, "flare") then
			-- It shines where they look, from beside their head.
			set_light(player, 20, vector.create(255, 240, 200), 4, 50, nil, vector.create(0, -0.3, 0))
		end
	end
end
```

## set_shine

`set_shine(entity, pattern)`

Changes how the lights that belong to an entity shine, from the end of this step on. A `lamp` decides this itself: set its `on` and `pattern` instead.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One that lights of the map name |
| `pattern` | text | 1 to 32 letters, ten for each second, again and again: from `a` for dark to `z` for as bright as the map says. `z` is on, `a` is off, and `zzzazzaz` flickers |

```luau
-- Its lights flicker for two seconds, and then go out.
function used(self)
	set_shine(self, "zzzazzaz")
	set_timer(self, 2)
end

function timer(self)
	set_shine(self, "a")
end
```

## set_sound

`set_sound(carrier, sound, distance?, volume?, fade?)`

Gives something a sound that goes on without a pause and moves along with it, until `take_sound` or until it is gone. Each has one at most. Setting another volume or distance changes the one that is heard, without starting it again, and setting the same one again changes nothing. 128 can go on at once, counting each `sound_source` of the map, and one more is a mistake.

| Input | Value | Description |
| --- | --- | --- |
| `carrier` | any value | A player, an entity with shapes, or the number of a flight from `launch` |
| `sound` | text | As for `play_sound` |
| `distance` | number, optional | How many metres away it becomes silent, up to 1000. 22 unless given |
| `volume` | number, optional | From 0 for silent to 1 for as loud as the file. 1 unless given |
| `fade` | number, optional | How many seconds it takes to come, to go and to change, up to 60. 0.5 unless given |

```luau
function used(self)
	-- It hums for whoever is within 12 metres, and gets louder in two seconds.
	set_sound(self, "hum", 12, 0.25, 2)
	set_timer(self, 0.3)
end

function timer(self)
	set_sound(self, "hum", 12, 1, 2)
end
```

## set_strength

`set_strength(entity, strength, seconds?)`

Changes how strong the wind, conveyors, jump pads and currents are that an entity switches. It begins a quarter of a second later, so that every player feels it at the same moment as they see it. To change it slowly, say how long it takes instead of calling this again and again. A `flow` and a `rotor` decide this themselves: activate them, or set the `strength` of a flow.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One that forces or water of the map name |
| `strength` | number | From -1 to 1: 1 is as strong as the map says, 0 is off, and less than 0 goes the other way |
| `seconds` | number, optional | How long the change takes, from 0 to 600. 0 by default |

```luau
-- A fan that slows down over three seconds.
function activated(self)
	set_strength(self, 0, 3)
end
```

## set_timer

`set_timer(entity, seconds?)`

Calls the script's function `timer` once, after some time. Each entity has one timer, so this replaces what was set before.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One of the script's own type |
| `seconds` | number, optional | How long. Stops the timer unless given |

```luau
function used(self)
	set_timer(self, 0.5)
end

function timer(self)
	log("half a second is over")
end
```

## shake_screen

`shake_screen(place, strength, seconds, distance?)`

Shakes the view of players near a place, less with the distance and the time. Where they aim and walk stays the same.

| Input | Value | Description |
| --- | --- | --- |
| `place` | vector | Where in the world it is strongest |
| `strength` | number | How far the view turns there, in degrees, up to 10. 1 is a lot already |
| `seconds` | number | How long it takes to calm down, up to 60 |
| `distance` | number, optional | How many metres away nothing shakes, up to 1000. 22 unless given |

```luau
function used(self)
	-- Felt up to 40 metres away.
	shake_screen(place(self), 2, 1.5, 40)
	play_sound("explosion", self, 60)
end
```

## share

`share(property)`

Lets the game of every player know a property added before, so that view scripts can read it with `shared_value`. It only works for entities with a name, and not for references to entities. Players get nothing in place of a text longer than 128 bytes.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | Its name |

```luau
state("charge", 100, "How full it is, in percent")
share("charge")

function activated(self)
	set(self, "charge", get(self, "charge") - 10)
end
```

## shatter

`shatter(entity, comes_back?)`

Like `remove`, but players see and hear its shapes break into pieces. What comes back later is only hidden, until `show`. Otherwise the entity is gone at once, so read its properties first; `activate_links` still works in the same step.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `comes_back` | yes or no, optional | Hides its shapes as `hide` does, and keeps the entity. No unless given |

```luau
function used(self)
	-- Comes back after 20 seconds. `shatter(self)` alone would be for good.
	shatter(self, true)
	set_timer(self, 20)
end

function timer(self)
	show(self)
end
```

## shine

`shine(entity) -> pattern`

Tells how the lights that belong to an entity shine.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One that lights of the map name |

| Result | Value | Description |
| --- | --- | --- |
| `pattern` | text | As for `set_shine`. `z` if nothing has changed it, also without any lights |

```luau
-- A switch for its own lights.
function activated(self)
	set_shine(self, if shine(self) == "a" then "z" else "a")
end
```

## show

`show(entity)`

Shows the shapes of an entity again after `hide`. While a player is in their place they stay away, so that nobody is trapped in them.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One with shapes |

```luau
-- Two lamps in the same place, one of them lit.
function activated(self)
	hide(self)
	show(find("gate"))
end
```

## show_message

`show_message(text, seconds, player?)`

Writes a line in the upper middle of the screen. The last 3 are shown. The same text again only stays longer.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | At most 200 bytes. Control characters are left out |
| `seconds` | number | How long it stays, up to 60 |
| `player` | player, optional | Who sees it. Everyone unless given |

```luau
function used(self)
	show_message("The gate opens in 10 seconds", 4)
	show_message("You pressed the button", 4, user(self))
end
```

## show_text

`show_text(place, text?, player?)`

Keeps a text on the screen, such as a score, until it is replaced or taken away. Players who join later see it too.

| Input | Value | Description |
| --- | --- | --- |
| `place` | text | `top left`, `top`, `top right`, `bottom left`, `bottom` or `bottom right` |
| `text` | text, optional | At most 150 bytes in 6 lines. Without one, the place is empty again |
| `player` | player, optional | Who sees it, instead of the text for everyone in this place. Everyone unless given |

```luau
state("uses", 0, "How often anyone used it")

function used(self)
	set(self, "uses", get(self, "uses") + 1)
	show_text("top", `Uses: {get(self, "uses")}`)
	show_text("bottom", "Press E again", user(self))
	set_timer(self, 0.2)
end

function timer(self)
	show_text("bottom", nil, user(self))
end
```

## size

`size(entity) -> size, middle`

Tells how large the shapes of an entity are, so that a script need not know the map.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `size` | vector | Of the box around them, in metres along the axes of the map, as the map puts them |
| `middle` | vector | Of that box, where the map puts them. `place` tells where it is now |

```luau
function used(self)
	-- Up by its own height, however high the map makes it.
	local box = size(self)
	move_to(self, vector.create(0, 0, box.z), 4)
end
```

## state

`state(property, default?, description)`

Adds a property that maps can't set. Everything that an entity has to remember belongs in one, because variables of the script are lost when it starts again.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | Its name |
| `default` | any value, optional | What it is at first, which also decides its kind. Nothing for an entity |
| `description` | text | What it is for |

```luau
state("uses", 0, "How often players have used it")

function used(self)
	set(self, "uses", get(self, "uses") + 1)
end
```

## strength

`strength(entity) -> strength`

Tells how strong the forces and currents that an entity switches are now.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One that forces or water of the map name |

| Result | Value | Description |
| --- | --- | --- |
| `strength` | number | As for `set_strength`. 1 if nothing has changed it, also without any |

```luau
-- Turns a conveyor around.
function activated(self)
	set_strength(self, -strength(self))
end
```

## strike

`strike(entity, strength, push?, player?)`

Gives an entity a blow. Its script hears of it with `struck`, a `breakable` breaks, and a `pushable` gets the push. 1024 blows count in a step.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `strength` | number | What that means is up to the game, from 0 to 1000000. Nothing breaks from 0 |
| `push` | vector, optional | Speed that it gets, in metres per second. None unless given |
| `player` | player, optional | Who is behind it, if anyone |

```luau
state("left", 3, "How much it can still take")

function used(self)
	strike(self, 2, vector.zero, user(self))
	strike(self, 1)
end

function struck(self, player, strength)
	set(self, "left", get(self, "left") - strength)
	if get(self, "left") <= 0 then
		shatter(self)
	end
end
```

## take_light

`take_light(carrier)`

Takes away the light that `set_light` gave. Without one, nothing happens.

| Input | Value | Description |
| --- | --- | --- |
| `carrier` | any value | As for `set_light` |

```luau
function used(self)
	-- It glows red for a while.
	set_light(self, 6, vector.create(255, 40, 20), 2)
	set_timer(self, 0.3)
end

function timer(self)
	take_light(self)
	log("dark again")
end
```

## take_sound

`take_sound(carrier)`

Ends the sound that `set_sound` gave, which fades out. Without one, nothing happens.

| Input | Value | Description |
| --- | --- | --- |
| `carrier` | any value | As for `set_sound` |

```luau
function used(self)
	set_sound(self, "alarm")
	set_timer(self, 0.3)
end

function timer(self)
	take_sound(self)
	log("quiet again")
end
```

## teleport

`teleport(player, place, direction?) -> had_room`

Puts a player somewhere at once, standing still. Use `push` afterwards to give them speed. They need room there: without it, nothing happens, and the script can try again in a later step. Other functions find them there from now on. If they have fallen, they stand up there.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `place` | vector | Where their feet arrive |
| `direction` | vector, optional | Where they look then, seen from above. As before unless given |

| Result | Value | Description |
| --- | --- | --- |
| `had_room` | yes or no | False if a shape or another player is in that place, or if it is not in the map |

```luau
function used(self)
	local player = user(self)
	if player and not teleport(player, vector.create(0, -6, 0), vector.create(0, 1, 0)) then
		show_message("Somebody is in the way", 2, player)
	end
end
```

## tell

`tell(message, a?, b?, c?, d?, e?, f?, g?, h?)`

Tells something to every entity whose script has a function `told`, also to this one. That gets the message and the values, once and in order, in this step or the next. The last 1024 messages wait for whoever has not heard them.

| Input | Value | Description |
| --- | --- | --- |
| `message` | text | What the scripts of the game call it, in 1 to 64 bytes |
| `a` | any value, optional | Any value but a list. A text can have 256 bytes |
| `b` | any value, optional | Any value but a list. A text can have 256 bytes |
| `c` | any value, optional | Any value but a list. A text can have 256 bytes |
| `d` | any value, optional | Any value but a list. A text can have 256 bytes |
| `e` | any value, optional | Any value but a list. A text can have 256 bytes |
| `f` | any value, optional | Any value but a list. A text can have 256 bytes |
| `g` | any value, optional | Any value but a list. A text can have 256 bytes |
| `h` | any value, optional | Any value but a list. A text can have 256 bytes |

```luau
function used(self)
	tell("goal", user(self), 3)
end

-- Every script can have this function, also in other files.
function told(self, message, player, points)
	if message == "goal" and player then
		show_message(`{points} points for you`, 4, player)
	end
end
```

## time

`time() -> seconds`

Tells how long the world has been running.

| Result | Value | Description |
| --- | --- | --- |
| `seconds` | number | Seconds of the game |

```luau
state("ready_at", 0, "When it works again")

function used(self)
	if time() >= get(self, "ready_at") then
		set(self, "ready_at", time() + 5)
		log("it works")
	end
end
```

## trace

`trace(from, to) -> place?, surface?, entity?, player?, material?`

Follows a straight line to the first thing it hits: a player, or shapes of the map or an entity. It passes through whatever it starts in, so it can start at `place(self)` or at the eyes of a player.

| Input | Value | Description |
| --- | --- | --- |
| `from` | vector | Where it starts, at most 1000 metres from the middle of the map |
| `to` | vector | Where it ends, also at most 1000 metres from there |

| Result | Value | Description |
| --- | --- | --- |
| `place` | vector, optional | Where it hits. Nothing if it gets to its end |
| `surface` | vector, optional | Straight out of the surface, with a length of 1 |
| `entity` | entity, optional | Whose shapes it hits, if they have one |
| `player` | player, optional | Whom it hits |
| `material` | text, optional | What the map calls the texture or material there. Nothing for players and models |

```luau
function activated(self)
	local from = place(self)
	local hit, surface, entity, player, material = trace(from, from + vector.create(20, 0, 0))
	if player then
		log("a player is in the way")
	elseif entity then
		log(`{name(entity)} is in the way`)
	elseif hit then
		log(`the map is in the way, with its material {material}`)
	end
end
```

## turn_to

`turn_to(entity, degrees, speed?, delay?, hinge?, axis?)`

Turns the shapes of an entity around a line. They stop if something is in the way. Without a speed they are there at the end of this step, without a sound and without pushing or carrying anyone. If a player is in that place, they stay hidden until it is free.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `degrees` | number | From how the map puts them. Seen against the axis, to the left. Negative to the right. Can be more than a whole turn |
| `speed` | number, optional | Degrees per second. At once unless given. No part goes faster than 36 metres per second |
| `delay` | number, optional | Seconds until they start. With 0.25, distant players see even the start smoothly |
| `hinge` | vector, optional | A place on the line, where the map puts it. The middle of the shapes unless given |
| `axis` | vector, optional | The direction of the line that they turn around. Upright unless given |

```luau
function used(self)
	-- A door that opens around one of its edges in half a second.
	turn_to(self, 90, 180, 0, vector.create(1, 0, 0))
end
```

## turned

`turned(entity, axis?) -> degrees`

Tells how far the shapes of an entity are turned from how the map puts them.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `axis` | vector, optional | The direction of the line that they turn around. Upright unless given |

| Result | Value | Description |
| --- | --- | --- |
| `degrees` | number | Seen against the axis, to the left. Negative to the right |

```luau
function used(self)
	-- An eighth of a turn more each time.
	turn_to(self, turned(self) + 45, 360)
end
```

## type_of

`type_of(entity) -> type`

Tells the type of an entity.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `type` | text | Its name, as maps write it |

```luau
function activated(self)
	log(`this is a {type_of(self)} near a {type_of(find("gate"))}`)
end
```

## unit

`unit(property, unit, step?)`

Says what the numbers of a property count, and by how much they usually change.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | The name of one that `property` has added |
| `unit` | text | Such as `m`, `m/s`, `s` or `degrees`, up to 16 bytes |
| `step` | number, optional | More than 0. 1 unless given |

```luau
property("speed", 4, "How fast it goes")
unit("speed", "m/s", 0.5)
```

## user

`user(entity) -> player?`

Tells which player used, touched, struck or activated an entity last, also through a button or other entities in between.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `player` | player, optional | Nothing if it was no player, or one who has left |

```luau
function used(self)
	local player = user(self)
	if player then
		play_sound("welcome", (player_place(player)))
	end
end
```

## was_pressed

`was_pressed(player, action) -> pressed`

Tells whether a player pressed the key of one of the game's own actions since the last step. Holding it down is one press.

| Input | Value | Description |
| --- | --- | --- |
| `player` | player | Which one |
| `action` | text | Its name in the file of the game's controls. It has neither `does` nor `request` there |

| Result | Value | Description |
| --- | --- | --- |
| `pressed` | yes or no | Whether they did |

```luau
function tick(self)
	for _, player in players() do
		if was_pressed(player, "flare") then
			show_message("No flares left", 2, player)
		end
	end
end
```
