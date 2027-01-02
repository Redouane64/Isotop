# Scripts

Scripts define what entities in a map do, without any Rust. They are text files in the `scripts` folder of a [project](projects.md), written in [Luau](https://luau.org), a small typed language made for games. They run on the server, and players see what they do. [View scripts](view-scripts.md) in a folder of their own run in the game of each player instead, for displays on the screen.

## Your first script

This makes a pillar that sinks into the floor when a player uses it, and comes back later. Save it as `scripts/pillar.luau`:

```luau
entity_type("pillar", "Sinks into the floor for a while when a player uses it")
needs_shapes()
property("depth", 1.9, "How far it sinks, in metres")
property("wait", 3, "Seconds until it comes back")
state("uses", 0, "How often players have used it")

function used(self)
	set(self, "uses", get(self, "uses") + 1)
	move_to(self, vector.create(0, 0, -get(self, "depth")), 4)
	set_timer(self, get(self, "wait"))
	log(`{name(self)} was used`)
end

function timer(self)
	move_to(self, vector.zero, 4)
end
```

Then put one into a [map](maps.md):

```text
entity pillar name pillar wait 2
box min 1 -0.5 0 max 1.5 0.5 2 texture metal entity pillar
```

`isotope-editor compile-map --folder my-game` says whether the script and the map fit together, and `isotope-game --project my-game` plays it. Press E in front of the pillar.

A file defines one type. The part outside its functions describes the type, and the engine calls these functions, if the script has them, with the entity. It finds them by their names, so a second `entity_type` in the same file is a mistake: nothing could say whose `used` or `tick` is meant, and the variables, the time and the memory of a script belong to its file as a whole. A game with many small types has many small files.

| Function | When |
|---|---|
| `started(self)` | The entity is new: this is its first step |
| `activated(self)` | Something activated it, such as a button. Others can only link to types with this function. |
| `used(self)` | A player pressed the use key in front of it. It gets the property `use`, with which a map can turn that off, except for a player who [controls it](#let-players-control-something). |
| `released(self)` | The last player who held the use key let go, turned away or left. It also gets `use`. |
| `blocked(self)` | Something was in the way of its shapes, so they stopped. Call `move_to`, `turn_to` or `follow_path` again to go on. |
| `arrived(self)` | Its shapes came to the end of a `move_to` or `turn_to` with a speed, or of a `follow_path` with a distance. It gets no call for one that was blocked or replaced on the way. |
| `touched(self, player)` | A player came to the box around its shapes, or closer than 5 centimetres. The next call for the same player is after they went away and came back. |
| `stepped_on(self, player)` | A player began to stand on its shapes, also after a jump. `riders(self)` lists who still does. |
| `flight_hit(self, flight, place, entity, player)` | Something that this entity owns hit something. `flight` is the number that [`launch`](script-functions.md#launch) returned. `entity` and `player` say what it hit, and both are `nil` for the map itself. One that bounces can hit many times. |
| `flight_ended(self, flight, place)` | Something that this entity owns flies no more: it hit something, its time was over, it left the map, or newer ones took its place. If a hit ended it, `flight_hit` comes first. |
| `struck(self, player, strength)` | Something gave it a blow with [`strike`](script-functions.md#strike). `player` is `nil` if no player was behind it, and can have left. Blows of the same player in one step count as one, with their strength added up. |
| `told(self, message, ...)` | A script [told](script-functions.md#tell) everyone a message, with the values that follow. See [Messages](#messages). |
| `said(self, player, channel, text)` | A player wrote something, in a part of the kind `say` in a [menu](menus.md). `channel` is what the game calls this kind of text, and empty if that part names none. See [Players who write to each other](#players-who-write-to-each-other). |
| `changed(self)` | Another script has changed one of its properties with `set` |
| `timer(self)` | The time given to `set_timer` is over |
| `tick(self)` | At every step of the game, 60 times a second. Leave it out if one of the others is enough, because it takes time even when nothing happens. |

[Functions for scripts](script-functions.md) lists everything that they can call.

A script finds other entities by their name, with `find` and `find_all`, or by their type, with [`find_type`](script-functions.md#find_type). [`type_of`](script-functions.md#type_of) tells the type of one, and [`size`](script-functions.md#size) how large its shapes are, so that no script has to repeat the measures of a map.

**Keep what an entity has to remember in its properties**, with `state`, not in variables of the script. All entities of a type share the variables, and they are lost when the script starts again.

**Only the script of a type changes its state.** Every script can read all properties with `get`, and `set` those that a map can choose, which the other script hears with `changed`. But `set` on what another type added with `state` is a mistake, and so is `set_timer`, because the script of that type relies on what it remembers. [Tell](#messages) it a message instead, or `activate` it, and let its own script change the state.

**Read an entity before you take it away.** After `remove` or `shatter`, the entity is gone at once, with its properties. Only `activate_links` still works in the same step, so a pane can call `shatter(self)` and then `activate_links(self, "targets")`, or the other way round. With `shatter(self, true)` it stays, and only its shapes are hidden.

## Help whoever builds the map

A script can say what its properties allow. The editor and coding agents then offer the right values:

```luau
entity_type("lift_door", "Slides away when something activates it")
icon("door")
property("way", vector.create(0, 0, 2), "Where it goes")
means("way", "way")
property("speed", 2, "How fast it goes")
range("speed", 0.1, 10)
unit("speed", "m/s", 0.5)
property("mode", "once", "How often it works")
choices("mode", "once always", { "It stays open", "It closes again" })
```

| Function | Says |
|---|---|
| [`choices`](script-functions.md#choices) | The only texts that a property can have. A map with another one gets a warning. |
| [`range`](script-functions.md#range) | The smallest and the largest number that make sense. A map can still have others. |
| [`unit`](script-functions.md#unit) | What a number counts, and by how much it usually changes |
| [`means`](script-functions.md#means) | What a value stands for, such as a material, a sound, a color or a place |
| [`icon`](script-functions.md#icon) | The icon of the type in the editor |

## Messages

Scripts tell each other what happens in the game with `tell`, and hear it with `told`. What a message means is up to them. Here, a gong tells who rang it, and a scoreboard in a file of its own counts:

```luau
entity_type("gong", "Rings when a player uses it")
needs_shapes()

function used(self)
	tell("rung", user(self), 1)
end
```

```luau
entity_type("scoreboard", "Shows how often a gong was rung")
state("points", 0, "All of them so far")

function told(self, message, player, points)
	if message == "rung" then
		set(self, "points", get(self, "points") + points)
		show_text("top", `Points: {get(self, "points")}`)
	end
end
```

Every entity with `told` hears each message once, in the order in which they were sent: entities that have not had their turn yet in the same step, and the others in the next. Whoever tells something hears it too. An entity that was created later does not. A [saved game](saves.md) keeps the messages that someone still has to hear.

A message has a name and up to 8 values: numbers, texts, `true` or `false`, vectors, entities, players or `nil`. A player can have left by the time it is heard, and an entity can be gone, so ask `is_playing` or `exists` if you wait.

## An alarm

This alarm sounds when a player crosses its beam. Save it as `scripts/alarm.luau`, and a sound as `sounds/alarm.wav`:

```luau
entity_type("alarm", "Sounds when a player crosses its beam")
needs_shapes()
property("beam", vector.create(4, 0, 0), "Where the beam ends, in metres from the middle of its shapes")
property("pause", 2, "Seconds until it can sound again")
state("ready_at", 0, "When it can sound again")

function tick(self)
	if time() < get(self, "ready_at") then
		return
	end
	local from = place(self)
	local _, _, _, player = trace(from, from + get(self, "beam"))
	if player then
		set(self, "ready_at", time() + get(self, "pause"))
		play_sound("alarm", self)
	end
end
```

In a map, this one guards a way 4 metres wide:

```text
entity alarm name alarm beam "0 4 0"
box min 2 -2.2 0.9 max 2.2 -2 1.1 texture metal entity alarm
```

`trace` returns the place it hits, the direction of the surface, the entity, the player and the material. `play_sound` takes that material, so that a hit can [sound different on each surface](materials.md#surfaces-for-sounds-and-effects). What is in the way hides the beam behind it, also a closed door.

## Players

Scripts get players from `players`, `trace`, `player_trace`, `told`, `said` and `user`, which tells who used or activated an entity. A player is not an entity: `name(player)` is a mistake, and `player_place(self)` too. Of the person and the computer behind a player, scripts only learn the name that the player chose, with [`player_name`](script-functions.md#player_name), and how slow the connection is, with [`player_delay`](script-functions.md#player_delay).

A player can leave at any time. Then `is_playing` returns false, and never true again, even if the same person comes back. The other functions fail for that player. Properties can't keep players, because players get another number when a saved game is loaded.

[`is_held` and `was_pressed`](controls.md#in-scripts) tell what a player does with the keys of actions that the game named itself. There is no function for the settings of a player, because each has their own: only [view scripts](view-scripts.md#keys-settings-and-menus) can read them.

`show_message` writes a line on the screen of one player or of everyone, `flash_screen` fills the view with a color for a moment, [`cover_screen`](script-functions.md#cover_screen) fades to a color that stays, and `shake_screen` shakes the view of whoever is near a place. `burst` shows glowing pieces that fly apart. They change neither the aim nor the way anyone walks.

For an end that fades to black, call `cover_screen(vector.zero, 3)`. The crosshair, the texts of `show_text` and what [view scripts](view-scripts.md#a-text-in-the-middle-of-the-screen) draw stay in front of the color, so the last words can stand on it. `flash_screen` with the same color lets the view come back. It is never left out, though it may begin a moment later, and another `cover_screen` changes the color without showing the world in between. Players only see a cover that began while they were in the game, so show it again for someone who joins later.

[`player_fall`](script-functions.md#player_fall) lets a player go limp and [`player_rise`](script-functions.md#player_rise) lets them stand again. [Ragdolls](models.md#ragdolls) has an example.

[`carrier`](script-functions.md#carrier) tells who carries something that players can pick up, such as a small [`pushable`](maps.md#things-to-push-and-carry), and [`player_carries`](script-functions.md#player_carries) what a player carries. [`player_let_go`](script-functions.md#player_let_go) takes it out of their hands, and it falls where they stand.

[`reach`](script-functions.md#reach) finds who and what is near a place and not behind a wall, for example to push everyone around it.

`show_text` keeps a text on the screen until it is replaced, such as a score or the time that is left. There are six places for it, along the top and the bottom. What one player gets covers the text for everyone in the same place, and whoever joins later sees it too.

## Let players control something

With [`player_control`](script-functions.md#player_control), a player controls an entity instead of themselves, such as a camera on a wall, a crane or a gun on a stand. What it then does is up to its script:

```luau
entity_type("crane", "A hook that a player moves with the keys for walking")
needs_shapes()
property("camera", vector.zero, "From where the player sees")
means("camera", "place")

function used(self)
	local player = user(self)
	if not player then
		return
	elseif player_controls(player) == self then
		player_control(player) -- They have had enough.
	elseif not player_control(player, self, get(self, "camera"), vector.create(0, 1, 0), 45, 30) then
		show_message("Someone else is at the controls", 2, player)
	end
end

function tick(self)
	local player = controller(self)
	if player then
		local forward, right = player_wish(player)
		move_to(self, offset(self) + vector.create(right, forward, 0), 2)
	end
end
```

- **The player stands still** and doesn't use what they hold. Lifts and trains still carry them, and others can push and hit them.
- **The script gets what they do:** [`player_wish`](script-functions.md#player_wish) tells where they want to go, `player_look` where they look, and `is_held` and `was_pressed` what they do with the keys of the game. The use key calls `used` of the entity, wherever they look and even if the map says `use false`, so that a script can let them go.
- **The view** comes from the place that you give as `camera`, and moves with the entity. Without one, they see with their own eyes, which suits a gun on a stand. They look around at once, also with a slow connection, but never further than the limits `aside` and `upward`. These limits stay fixed to the world: if what the player controls turns, such as a gun on a vehicle, call `player_control` again with the new direction whenever it has turned.
- **One player** controls an entity at a time, and one entity. `player_control` returns false if someone else does already.
- **It ends** when a script calls `player_control(player)`, when the player leaves or when the entity is gone. [Saved games](saves.md) go on with it.

`examples/showcase` has both kinds, on the firing line of its range: `scripts/wall_camera.luau` belongs to the screen there, and `scripts/mounted_gun.luau` to the gun on the stand.

## Players who write to each other

The engine gives nobody what a player writes. It calls `said` in the scripts of the game, and [`send_text`](script-functions.md#send_text) sends a text on to whom the script chooses. So without a script like this one, nobody gets any text. This one gives a text to everyone, or only to the team if the channel is `team`:

```luau
entity_type("chat", "Gives teams to players, and passes on what they write")

-- "red" or "blue" for each player.
local teams = {}

local function choose_team(player)
	local red, blue = 0, 0
	for _, team in teams do
		if team == "red" then
			red += 1
		else
			blue += 1
		end
	end
	teams[player] = if red > blue then "blue" else "red"
	-- For lists of players.
	set_column(player, "team", teams[player])
end

function tick(self)
	for player in teams do
		if not is_playing(player) then
			teams[player] = nil
		end
	end
	for _, player in players() do
		if not teams[player] then
			choose_team(player)
		end
	end
end

function said(self, player, channel, text)
	if channel ~= "team" then
		send_text(text, player)
		return
	end
	local team = {}
	for _, other in players() do
		if teams[other] and teams[other] == teams[player] then
			table.insert(team, other)
		end
	end
	send_text(text, player, team, "team")
end
```

Put one into the map, without shapes: `entity chat`.

- **Players write** in a [menu](menus.md) with a part of the kind `say`, which also names the channel. A player can change their own game and write with any channel, so check it before you rely on it.
- **They read** it in a [view script](view-scripts.md#chat-and-a-list-of-players) or a menu of the game. The engine shows nothing by itself.
- **Who wrote it** is the second input of `send_text`, and never belongs into the text: players could write such a name themselves. Without this input, the game itself says the text, such as `send_text("The red team wins")`.
- **Whoever wrote a text** only gets it if the script sends it to them too, as this one does.
- **To nobody** is an empty list. `nil` in its place is everyone.
- **When the map changes,** [no text is lost](multiplayer-security.md#when-the-map-changes). What a player wrote in the last moment can reach the scripts of the new map instead, which then choose who gets it. `players` leaves out those who are still on their way to this map. A text to `nil` waits for them, but one to a list of players doesn't.

[`set_column`](script-functions.md#set_column) puts a value beside the name of a player, such as the team here or points, for a list of players.

## Sharing values with players

Players only see where the shapes of an entity are. `share` lets their games know a property too, so that [view scripts](view-scripts.md#what-the-server-shares) can show it, such as how full a generator is:

```luau
entity_type("generator", "Runs until it is empty")
state("charge", 100, "How full it is, in percent")
share("charge")

function tick(self)
	set(self, "charge", math.max(0, get(self, "charge") - 0.01))
end
```

View scripts find the entity by its name, so one without a name shares nothing, and of several with the same name, the oldest counts. Share only what every player may know. References to entities can't be shared, and players get nothing in place of a text longer than 128 bytes. 4096 values can be shared at a time. New ones beyond that wait until others are gone.

## Things that fly

[`launch`](script-functions.md#launch) lets something fly, such as a ball. By itself, that does nothing to what it hits. The entity given as `owner` hears of each hit with `flight_hit` and of the end with `flight_ended`, and its script decides what they mean.

- It flies with its front ahead, or tumbles if it bounces. The model is one from the folder `models`, shown as at rest, and gets the light of the place where it is. For hits, it is a box of 10 centimetres, whatever the model looks like.
- It hits walls, everything in the map that has shapes, and players. It passes through the `player` who launched it for the first quarter of a second. Later, it can hit them too.
- One that bounces loses speed each time until it lies on the floor. A lift takes it along, and it falls when what it lies on is gone.
- Water does not slow it down.
- It disappears outside the map, after a minute, or when 64 newer ones fly.
- A [saved game](saves.md) keeps it, but not who launched it.

The server does not send where things are, but the path of each from its last bounce on. The game of each player calculates the rest and shows it a tenth of a second late, as other players, so that it knows of most bounces before it shows them. In the engine, this is `World::launch` in the crate `world`, with `World::take_flight_hit` and `World::take_flight_end` for the logic of the owner.

## Marks on surfaces

[`place_mark`](script-functions.md#place_mark) leaves a flat picture where something hit, such as a hole, a burn or paint. It takes what [`trace`](script-functions.md#trace) and [`player_trace`](script-functions.md#player_trace) return:

```luau
function used(self)
	local player = user(self)
	if player then
		local at, surface, entity = player_trace(player, player_look(player), 50)
		if at and surface then
			place_mark("paint", at, surface, 0.4, entity, random(0, 360))
		end
	end
end
```

- **With the `entity`** that was hit, the mark moves with it, such as with a door.
- **Each surface can have its own picture.** Where the [material](materials.md#surfaces-for-sounds-and-effects) is of `metal`, the game shows `paint_metal` if the project has it, and `paint` otherwise.
- **The 128 newest stay.** Older ones fade. They are for the eyes only: a saved game doesn't keep them, and who joins later doesn't see those from before.

A map can also [place them](maps.md#sprites-and-marks) itself. Those always stay.

## Lights

[`set_light`](script-functions.md#set_light) gives a light to a player, an entity with shapes or something that flies, and it moves along with them until [`take_light`](script-functions.md#take_light). Here, each player has one that they switch with a key. It needs an [action of the game's own](controls.md#in-scripts) with the name `light`:

```luau
entity_type("player_lights", "Gives every player a light that they switch with a key")

-- Who has it on.
local lit = {}

function tick(self)
	for player in lit do
		if not is_playing(player) then
			lit[player] = nil
		end
	end
	for _, player in players() do
		if was_pressed(player, "light") then
			lit[player] = not lit[player]
			if lit[player] then
				-- 20 metres far and 45 degrees wide, a little to the right of their eyes.
				set_light(player, 20, vector.create(255, 240, 210), 4, 45, nil, vector.create(0, -0.2, 0))
			else
				take_light(player)
			end
		end
	end
end
```

Put one into the map, without shapes: `entity player_lights`. Everyone sees the lights of the other players too, but not of those who are hidden behind walls: servers say nothing about them.

- **With an `angle`**, it is a spotlight. By itself, that of a player points where they look.
- **[`flash_light`](script-functions.md#flash_light)** shows a light that fades within seconds, also in a place where nothing is, such as beside a `burst`.
- **They cast no shadows and cost frame rate**, as [all lights that move](maps.md#lights-that-move). For one on a lift or a train, the map can have a `moving_light`, without any script.
- **A saved game** keeps those of players and entities, but not those of what flies. The script above forgets who has it on, because variables aren't saved: where that matters, keep it in a `state`.

[`set_sound`](script-functions.md#set_sound) works in the same way for a sound that goes on, such as the engine of something that moves, and [`take_sound`](script-functions.md#take_sound) ends it. Players also hear those of someone behind a wall. One that stays in its place needs no script: see [Sounds](maps.md#sounds).

## Game modes

A game mode is a script like any other: its entity sits in a map and keeps the rules. [examples/game-modes](../examples/game-modes) has two, each with a map:

| Mode | Script | What it shows |
|---|---|---|
| King of the hill | `hill.luau` | Counts seconds for whoever stands alone on a platform, ends rounds and starts new ones |
| Race | `race.luau`, `flag.luau` | Players pass flags in their order. Keeps the best time |

Play them with `isotope-game --project examples/game-modes --map maps/hill.map`, or `maps/race.map`.

What a mode remembers about players goes in a table of the script with the player as the key, as in both examples, because properties can't keep players. The table is lost when a script [takes too long](#limits) and starts again. Leave out those who have left, with `is_playing`.

Whoever runs a server may want another game than you, such as longer rounds. Let them choose with [rules](servers.md#rules).

## Saving and other maps

Scripts can save the game, load it again, start another map and keep values for the whole game. [Saved games](saves.md#in-scripts) explains how.

## Mistakes

The log names the file and the line:

    scripts/pillar.luau:10: `set_timer`: `seconds` must be: number, not: text

A script that can't be loaded is left out, so the map has no entities of its type. `compile-map` and `check-project` list such mistakes.

Both also warn about wrong names inside functions, without running them:

- A function that doesn't exist, with the name that you probably meant, or that only scripts in another folder can call.
- A property that the script's own type doesn't have, as in `get(self, "fuond")`. This needs the name in quotes and an entity called `self`, so give that name only to entities of the script's own type.
- A value that [view scripts](view-scripts.md) read and no type shares.
- A `set` of state that only other types have, as in `set(door, "away", true)` when `away` is a `state` in another script. If the script's own type has a property with that name too, or any type has it as a `property`, it may be right and gets no warning.

Any other mistake inside a function, such as the one above, shows only when that function runs, and ends only that call. [`run-game`](commands.md#what-happened-in-a-game) plays the map without a window and lists those that happened on the way, and also what the scripts of entities wrote with `log`.

## Change a script while you play

Save a script, and the running game takes it over within about a second, also on a server that runs from a project folder. An exported game does not.

- **Entities stay**, with their properties, by name. A property that is new gets its default. One that a map can choose and that still has its old default gets the new one. So does one that now holds another kind of value.
- **Variables of the script start afresh**, and `started` is only called again if the old script had no such function.
- **A mistake changes nothing:** the old script goes on, and the log says why. Save the file again once it is right.
- **New scripts count too**, for entities that other scripts create. A deleted script goes on until the game starts again.
- [Item scripts](item-scripts.md) and [view scripts](view-scripts.md) work the same way. Players keep their items, with the states whose names are still there. When you play on a server elsewhere, its own files decide what happens there.

## In a code editor

A code editor can know the functions of the engine, complete their names and report a wrong value before you play. This command writes what it needs into the file `isotope.d.luau` of your project:

    isotope-editor write-definitions --folder my-game

Use the command again after an update of Isotope. In Visual Studio Code, install the extension [Luau Language Server](https://github.com/JohnnyMorganz/luau-lsp), open the folder of the project and add this to its settings, in `.vscode/settings.json`:

```json
{
	"luau-lsp.platform.type": "standard",
	"luau-lsp.types.definitionFiles": { "@isotope": "isotope.d.luau" }
}
```

The types `Entity` and `Player` can describe your own functions, as in `function used(self: Entity)`. Add `--!strict` at the top of a script if you want Luau's strict checks as well; Isotope ignores that comment. The file has the functions for all three kinds of scripts, and the comment of each says in which folder it works. A code editor doesn't check that, but Isotope does.

## What a script can use

- The functions that the engine describes.
- From Luau's [standard library](https://luau.org/library): `bit32`, `coroutine`, `math`, `string` without `pack` and `unpack`, `table`, `utf8`, `vector`, and the basic functions such as `pairs` and `pcall`. `crates/script_luau/src/sandbox.rs` has the whole list.

Files, the network, the system, the clock, `print`, `require`, `loadstring` and compiled code are left out.

Positions are Luau's own `vector`. A script can keep an entity or a player, compare them and use them as keys, but not make one. Text for the engine has to be UTF-8.

Lists, such as the one from `find_all`, are ordinary tables that count from 1. Each is a copy, so changing it changes nothing in the engine. A list for the engine can have 1000 values, without holes or other lists in it.

## Limits

The server never waits long for scripts:

- **Time:** all scripts together get 4 of the 16.7 milliseconds of a step. When they are over, the other entities wait for the next step and go first there. So slow scripts run less often, but don't slow the game. A `tick` that is left out misses what `was_pressed` would have told it.
- **One call** can take 10 milliseconds. A script that takes longer is stopped, also if it catches its errors, and starts again after a rest. Its entities do nothing meanwhile. Each rest is twice as long as the last, up to about a minute, until the script has worked for a minute. When the computer is busy with other programs, that is not the script's fault: a pause counts as 1 millisecond at most. But after 50 milliseconds, without the longest pause, the call ends in any case.
- **After the rest**, the call that was stopped is made again, twice at most, but not `tick`. What else happened meanwhile, such as a press, is told then. So a door doesn't stay half open. A call can be stopped anywhere, so let functions change what the entity remembers last, after `move_to` and `set_timer`.
- **Memory:** all scripts share 128 MB in equal parts, of at most 8 MB. Too much counts like too much time.
- **The world:** a text can have 1024 bytes, a type 128 properties, and a project 128 scripts, together with those of its [packages](packages.md#who-wins). Scripts can't create more entities when there are 4096.
- **Messages:** the last 1024 wait for entities that have not heard them, and older ones are lost. A name has at most 64 bytes, and a text in a message 256. An entity that answers messages with messages hears its own answers in the next step.
- **Texts of players:** the last 256 wait for `said`, and older ones are lost. Scripts can send 256 in a step, and more are left out.
- **Blows:** 1024 in a step, of scripts and everything else together. More are left out.
- **Sounds:** 8 new ones in a step for all scripts together. More are left out.
- **Effects:** each player gets the last 5 flashes, shakes and messages of the last third of a second, and sees at most 3 flashes in a second.
- **Texts that stay:** 150 bytes in 6 lines for each of the six places.
- **Lines:** `trace` and `player_trace` count like any other time. A line of 10 metres takes some microseconds, but one across a map with thousands of shapes can take 0.3 milliseconds. Keep them short.
- **The log:** 100 lines a minute for all scripts together.

Some functions have limits of their own, because Luau can't interrupt them:

- `string.find`, `match`, `gmatch`, `gsub` and `split`: the length of the text times the length of the pattern is at most 67,108,864 (2^26).
- `string.format`, and every function between a script and the engine: at most 200 values.

Between calls and loops, Luau would not notice that the time is over. So the engine adds checks to scripts, and at most four slow steps, such as joining or comparing long texts, run between two of them. Each takes 2 milliseconds at most.

Reading a script can't be interrupted, so these rules keep it short:

- A script can have 256 KB. Those over 16 KB are not optimized, and run a little slower.
- In a script over 16 KB, about 200 blocks can be inside each other. Each `elseif`, and each part of a long calculation, counts like a block.
- Attributes, such as `@native`, and the character zero are refused. Comments such as `--!optimize 2` and `--!native` do nothing.

The memory for reading is not counted. The worst script that we found took 54 MB for a moment.

## Building it

All programs contain Luau, which needs a C++ compiler to build. The Cargo feature `luau` can be left out:

    cargo run --release -p isotope_game --no-default-features --features gl,soft
    cargo run --release -p isotope_server --no-default-features

On Linux, a program that you build then needs the C++ library `libstdc++.so.6`, which every desktop has but not every server, and a C library at least as new as yours. The programs that you can download need neither: `.github/workflows/ci.yml` builds them on Ubuntu 22.04, with the C++ library inside. To do the same, set `CXXSTDLIB_x86_64_unknown_linux_gnu` to `dylib:+verbatim=libstdc++.a`. On Fedora, that needs the package `libstdc++-static`.
