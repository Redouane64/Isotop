# Item scripts

An item script says what an item does while a player holds it: a torch that is switched on, a key that opens doors, a camera, a fishing rod or a gun. The engine has none of these. It only runs the script, and the game decides what its items are.

Item scripts are text files in the folder `item-scripts` of a [project](projects.md). The name of the file is the name of the item: `item-scripts/torch.luau` works while a player holds `torch`, which another script gives them with [`player_hold`](script-functions.md#player_hold). The name can have small letters, digits, `-` and `_`, at most 32. An item without a script is only something to look at. A project can have 64 of these files, together with those of its [packages](packages.md).

They are written like the [other scripts](scripts.md), but they run somewhere else and have [functions of their own](item-functions.md):

| | Scripts | Item scripts | View scripts |
|---|---|---|---|
| Folder | `scripts` | `item-scripts` | `view-scripts` |
| Run | On the server | On the server, and ahead of it in the game of the player who holds the item | In the game of every player |
| Decide | What happens in the world | What the keys of the player do with the item | What this player sees and hears |

## Your first item

This is a torch with a battery. Save it as `item-scripts/torch.luau`:

```luau
state("on", 0)
state("charge", 60)

function step(now)
	if pressed("light") and get("charge") > 0 then
		set("on", 1 - get("on"))
		play_sound("click", 5)
		tell("torch", get("on") == 1)
	end

	if get("on") == 1 then
		-- 60 steps in a second, so it lasts for a minute.
		set("charge", get("charge") - 1 / 60)
		if get("charge") <= 0 then
			set("on", 0)
			tell("torch", false)
		end
	end
end
```

`light` is one of the actions that the project names in its [controls](controls.md), with the key for it.

The engine calls `step` for everything that the player does, 60 times a second. `now` counts these ticks since the player took the item. After packets got lost it can jump a little or stay the same, so compare it with `>=`, never with `==`.

`tell` sends a message to the scripts on the server. One of them can have a function `told` and light a lamp. The item script itself can't reach the world.

## What it remembers

**Keep everything in `state`, never in variables of the script.** The engine keeps up to 8 numbers for each player and gives them to `get`. It needs them for this:

- The player's own game runs `step` at once, without waiting for the server, so that a key works without a delay. When the server says what really happened, the game goes back to the numbers from there and runs the steps since then again. A variable would count these twice.
- All players who hold the item share the script and its variables.

The numbers begin with their first values whenever a script gives the item to the player, also when they already hold the same one. In a [saved game](saves.md) and on the way to another map they stay.

A value that never changes, such as the longest time, can be an ordinary `local` outside the functions.

For the same reason, `step` must do the same thing each time it gets the same numbers and keys. `math.random` gives other numbers on the server than in the player's game. Leave chance to the script on the server that hears `told`.

[View scripts](view-scripts.md) of the player who holds the item read the numbers with [`own_state`](view-functions.md#own_state), for example to show how full the battery is.

A number has about 7 digits. Use 0 and 1 for no and yes.

## A pistol

A game with weapons builds them in the same way. This is `item-scripts/pistol.luau`, with 17 shots in the magazine:

```luau
local SIZE = 17

state("magazine", SIZE)
state("spare", 34)
state("ready", 0) -- when it can shoot again
state("loaded", 0) -- when the new magazine is in, or 0

function step(now)
	if get("loaded") > 0 then
		if now < get("loaded") then
			return
		end
		local taken = math.min(SIZE - get("magazine"), get("spare"))
		set("magazine", get("magazine") + taken)
		set("spare", get("spare") - taken)
		set("loaded", 0)
		tilt(0, 0)
	end

	local wants = pressed("reload") and get("magazine") < SIZE
	if (wants or get("magazine") == 0) and get("spare") > 0 then
		set("loaded", now + 90)
		tilt(-25, 10)
		act("reload")
		play_sound("pistol-reload", 15)
	elseif pressed("fire") and now >= get("ready") then
		if get("magazine") == 0 then
			play_sound("empty", 10)
			return
		end
		set("magazine", get("magazine") - 1)
		set("ready", now + 18)
		act("fire")
		kick(2, 0, 0.15)
		play_sound("pistol-shot", 80)
		tell("shot", 8, 80)
	end
end
```

`tell("shot", 8, 80)` calls `told(self, "shot", player, 8, 80)` in the scripts on the server. What 8 and 80 mean, and whether anyone gets hurt, is up to them.

[Build weapons for a game](weapons.md) shows the other side of this, with four finished weapons to copy.

## Keys

`held` says whether the player holds the key of an action, and `pressed` whether they have just begun to. For something that goes on while the key is held, use `held`.

While the player carries something else in their hands, such as a crate, no action counts. A key that was held then has to be let go first. So the key that throws the crate doesn't also use the item.

A name that the project doesn't have is a mistake, and the log lists those that it has.

## Mistakes and limits

The log names the file and the line of a mistake. A script that can't be loaded is left out, so its item does nothing. `check-project` and `compile-map` find such a script before you play, and functions that don't exist in the others. The game and the other scripts go on.

When a call of `step` makes a mistake or reaches a limit, none of it counts: no number changes, no sound is heard and no message is sent. A key that was pressed counts in the next call if it is still held.

A mistake ends only that one call. The next one runs as usual, and other players with the item notice nothing. The log mentions the first mistake of a script, the second, the fourth and so on.

The limits of time and memory do more, because the script has to start again. When it reaches them a second time, it rests for all players and then goes on by itself. Each rest is about twice as long as the last, from a thirtieth of a second up to about a minute, until `step` was called 1000 times in a row without reaching them. The same happens to a script that removes its own function `step`.

A changed script [counts at once](scripts.md#change-a-script-while-you-play), while the game runs.

- **Time:** one call can take 1 millisecond, and all of them together 4 in a step of the game. When these are over, the remaining calls do nothing in this step. The torch and the pistol need about a hundredth of a millisecond. A [pause](scripts.md#limits) that the system makes counts as 1 millisecond, so it can end a call too. That is no harm, because only that one call is lost.
- **Memory:** 1 MB for each script.
- **Numbers:** 8 in each script.
- **Sounds and messages:** 4 sounds and 8 messages in a call. More are a mistake.

What else a script [can use](scripts.md#what-a-script-can-use) is the same as on the server.

## For programs

The crate `item_scripts` runs these scripts. `ItemScripts::step` goes on by one command of a player: it changes the `ItemState` that it gets, and returns what the script did, such as sounds and messages. Server and client call it with the same scripts, and get the same results from the same input.

The server gets the scripts with `Server::set_item_scripts`, and the client with `Session::set_item_scripts` or in the `Connection` for `Client::join`. A client without the script of an item hears and sees what it does a little later, when the server says so.

With every snapshot, the client gets the state of its own player's item. It starts from there and runs the commands again that the server has not confirmed. `Session::own_item` has the result. The server says which command of the player caused a sound, so that the client can leave out what it has already played. If the server decided something else, the player hears that too, when the client learns of it.
