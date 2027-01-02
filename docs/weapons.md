# Build weapons for a game

The engine knows no weapons. It has no ammunition, no damage and no health, and a game without them has nothing to turn off. A game that wants weapons builds them from general tools: [item scripts](item-scripts.md), [scripts](scripts.md) and [view scripts](view-scripts.md).

`examples/showcase` does this with a pistol, a shotgun, a crowbar and grenades. This guide shows how they work, how to copy them into your project, and how to change them.

![A grenade bursts among the targets of the range](screenshots/weapon.png)

To try them, start the example with `isotope-game --project examples/showcase`. Go through the hall into the reactor, and through the door in its south wall into the armory. They hang on its west wall: E takes one and puts it back. South of the armory is a range, with a target that tells the damage of each hit. The way onto it is at the west end of the firing line.

## The parts

| File | What it does |
|---|---|
| `item-scripts/pistol.luau`, `shotgun.luau`, `crowbar.luau`, `grenade.luau` | What the keys do with the weapon in the hand: its pace, its magazine, its sounds and how it moves |
| `scripts/weapons.luau` | What a shot, a blow or a grenade does in the world |
| `scripts/rack.luau` | Gives a player an item, and takes it back |
| `scripts/target.luau` | Shows how much damage a player did |
| `view-scripts/ammunition.luau` | Shows how many shots are left |

A shot goes through them like this:

1. A player who holds the pistol presses the key of the action `fire`. `step` in `pistol.luau` sees that with `pressed`.
2. If the pistol is ready and has a shot left, `step` counts it with `set`. `play_sound`, `kick` and `act` let everyone notice it.
3. `step` says `tell("shot", 8, 80, 1, 1)`.
4. On the server, `weapons.luau` hears this in `told`. It follows the line of the shot with [`player_trace`](script-functions.md#player_trace), which finds what the player aimed at, [also with a slow connection](multiplayer-security.md#where-a-player-saw-the-others).
5. If the line hits an entity, `weapons.luau` gives it a blow with [`strike`](script-functions.md#strike). A [`breakable`](maps.md#things-that-break) breaks, a [`pushable`](maps.md#things-to-push-and-carry) moves, and any script can react with `struck`.
6. If it hits a player, `weapons.luau` says `tell("damage", ...)`. That does nothing by itself. A script that keeps the health of players can listen to it.
7. In the player's own game, `ammunition.luau` reads the new number with [`own_state`](view-functions.md#own_state).

Steps 1 to 3 also run in the game of the player, without waiting for the server. So they hear and see their shot at once. Only the server decides what it hits.

The names `fire`, `shot` and `damage` mean nothing to the engine. You can choose others, as long as your files agree.

A grenade says `tell("throw")` instead. `weapons.luau` lets it fly with [`launch`](script-functions.md#launch) and hears of its end in `flight_ended`. Then it makes the explosion from [`burst`](script-functions.md#burst), [`flash_light`](script-functions.md#flash_light), `shake_screen`, `flash_screen` and `play_sound`. [`reach`](script-functions.md#reach) finds who and what is near and not behind a wall.

## Copy them into your project

Copy these files from `examples/showcase` into the same folders of your project:

- All of `item-scripts`
- `scripts/weapons.luau`, `scripts/rack.luau` and, if you like, `scripts/target.luau`, and `scripts/falling.luau` with `entity falling  name falling` in the map, so that explosions knock players over
- `view-scripts/ammunition.luau`
- From `models`: `pistol.glb`, `shotgun.glb`, `crowbar.glb` and `grenade.glb`, and the file `.item.toml` beside each, which [says where it is in first person](models.md#things-to-hold)
- From `sounds`: `pistol-shot.wav`, `pistol-reload.wav`, `shotgun-shot.wav`, `shotgun-reload.wav`, `swing.wav`, `throw.wav`, `click.wav` and `explosion.wav`

For the arms of the players, also copy `player.glb`, `player.animations.toml` and `player.hitboxes.toml` from `models`, with the four footsteps from `sounds`. If you have a model of your own, name the actions `fire`, `reload`, `swing` and `throw` in [its file about the animations](models.md#a-file-about-the-animations). Without them, the weapons work, but the arms stay still.

Then name the two actions in [the controls](controls.md) of your project. If it has no such file yet, begin one with [the keys of the engine](controls.md#the-keys-of-the-engine), and name it in `isotope.toml`:

```toml
[fire]
label = "Fire"
keys = ["mouse left", "controller right trigger"]

[reload]
label = "Reload"
keys = ["R", "controller north"]
```

No key can belong to two actions, and `throw` has the left mouse button in the keys of the engine. Give it another key. Or leave it out, and write `throw_action fire` for the [things that players carry](maps.md#things-to-push-and-carry): then the same button throws them, and no weapon fires with that press.

Last, put this into your map. The entity `weapons` needs no shapes. Put only one into a map, because with two of them every shot counts twice:

```text
entity weapons  name weapons
entity rack  name pistol-rack  item pistol
box min 2 -0.4 1  max 2.1 0.4 1.5  texture metal  entity pistol-rack
```

`isotope-editor compile-map --folder my-game` and `check-project` find mistakes in all of this before you play. A map without the entity `weapons` has weapons that only make noise.

## Change them

Each weapon has its numbers at the top of its file. A second has 60 steps:

| In `pistol.luau` | Meaning |
|---|---|
| `SIZE` | Shots in a full magazine |
| `PACE` | Steps between two shots |
| `RELOAD` | Steps that a reload takes |
| `state("spare", 34)` | Shots that a player has besides, at the start |
| `tell("shot", 8, 80, 1, 1)` | The damage of a hit, how far it gets in metres, how far off it can be in degrees, and how many pellets there are |

The shotgun is the same file with other numbers: 8 pellets with 5 damage each, up to 5 degrees off. The crowbar is a shot that gets 1.2 metres far. The speed of a grenade, the time until it explodes and what the explosion does are at the top of `weapons.luau`.

**A new weapon** is a copy of one of these files with a new name. `item-scripts/rifle.luau` belongs to the item `rifle`, with the model `models/rifle.glb`. For one that goes on shooting while the key is held, ask `held` as the crowbar does:

```luau
	local shoots = held("fire") and now >= get("ready")
```

**Another way to get one:** a script gives a player a weapon with [`player_hold`](script-functions.md#player_hold). This is one to pick up, `scripts/pickup.luau`:

```luau
entity_type("pickup", "An item that players take by touching it")
needs_shapes()
property("item", "pistol", "The item that they get")

function touched(self, player)
	player_hold(player, get(self, "item"))
	remove(self)
end
```

A player holds one thing at a time. The weapon always begins with its first numbers, so whoever takes another pistol has a full one. In a [saved game](saves.md) and on the next map, players keep the weapon and its shots.

**Another kind of shot** is a message that `weapons.luau` doesn't know yet. Let the item script `tell` it, with up to 8 values, and add it to `told`. A rocket is a `launch` that does not bounce and has no time: then `flight_ended` comes with its first hit. A tool that pulls things closer is a `player_trace` and a `strike` with a push towards the player.

**Chance** belongs in `weapons.luau`, as in `scatter` there. The item script runs in two places, and `math.random` would give each of them [another number](item-scripts.md#what-it-remembers).

**The display** is an ordinary [view script](view-scripts.md). Change it, or leave it out. It shows any item that keeps a number `magazine`, and nothing for others.

## Health

What damage does to a player is up to the game. This script counts down from 100 and takes the weapon away at 0. Save it as `scripts/health.luau`, and add `entity health  name health` to the map:

```luau
entity_type("health", "Counts the health of the players")

local FULL = 100
local health = {}

function told(self, message, victim, shooter, damage, part)
	if message ~= "damage" or not victim or not is_playing(victim) then
		return
	end
	if part == "head" then
		damage *= 3
	end
	local left = (health[victim] or FULL) - damage
	if left <= 0 then
		left = FULL
		player_hold(victim)
		show_message("You are out. Get a new weapon.", 4, victim)
	end
	health[victim] = left
	show_text("bottom left", `Health {math.ceil(left)}`, victim)
end
```

`shooter` is nothing if whoever threw a grenade has left. Another game can count points here, freeze the player for a while, or not listen to `damage` at all.
