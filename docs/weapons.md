# Weapons

Players fire and reload with the actions that say `does = "fire"` and `does = "reload"` in the [controls](controls.md) of the project. The server decides when a weapon fires and what it hits. Players have no health yet, so a [script](#hits) decides what a hit does.

![A shot with the shotgun breaks glass and a crate](screenshots/weapon.png)

A weapon is a text file in the folder `weapons` of a [project](projects.md). This is a complete one, `weapons/pistol.toml`:

    kind = "bullets"
    model = "pistol"               # models/pistol.glb
    damage = 8
    range = 80
    spread = 1
    seconds_between_shots = 0.3
    magazine = 17
    spare = 34
    max_spare = 120
    reload_seconds = 1.5

    [sounds]
    fire = "pistol-shot"           # sounds/pistol-shot.wav
    empty = "click"
    reload = "pistol-reload"

    [actions]
    fire = "fire"
    reload = "reload"

## Settings

Only `kind` and `model` are required. A setting that does nothing for the kind of the weapon is a mistake, and so is one that this page does not name.

| Setting | Kinds | Value | Without it |
|---|---|---|---|
| `kind` | | What it does, as below | |
| `model` | All | Name of the model in the hand, without its folder and ending | |
| `damage` | All | What each hit does, from 0 to 1000. Each pellet counts on its own, and an explosion has its own damage. | 10 for bullets and melee, otherwise 0 |
| `seconds_between_shots` | All | From 0.05 to 10 | 0.5 |
| `automatic` | All | Whether it goes on firing while the button is held | `false` |
| `range` | Bullets, melee | How far it reaches in metres, from 0.1 to 1000 | 100 for bullets, 1 for melee |
| `pellets` | Bullets | How many fly at once, from 1 to 32 | 1 |
| `spread` | Bullets | How far a pellet can be off, in degrees to each side, from 0 to 45 | 0 |
| `speed` | Projectile, thrown | In metres a second, from 0.1 to 200 | 30 for a projectile, 12 for thrown |
| `bounces` | Projectile, thrown | Whether it bounces off what it hits | `false` |
| `magazine` | All but melee | Shots until it must be reloaded, from 1 to 1000. It is full at the start. | 10 |
| `spare` | All but melee | Further shots at the start, from 0 to 9999 | 0 |
| `max_spare` | All but melee | The most further shots a player can carry, from 0 to 9999 | As many as `spare` |
| `reload_seconds` | All but melee | From 0.1 to 20 | 1.5 |

| Kind | Meaning |
|---|---|
| `"bullets"` | Hits at once, along a line |
| `"melee"` | Hits what is close, and needs no ammunition |
| `"projectile"` | Fires something that flies |
| `"thrown"` | Is thrown by hand |

A projectile or something thrown can have `[explosion]`:

| Setting | Value | Without it |
|---|---|---|
| `after` | Seconds until it explodes, from 0.1 to 60. It also explodes when it hits something, unless it bounces. | Only a hit sets it off, so it can't bounce |
| `sound` | The [sound](assets.md) that it makes | None |
| `radius` | How far the explosion reaches in metres, from 0.1 to 50 | Required |
| `damage` | What it does in its middle, from 0 to 1000 | Required |

Something in the file must do damage.

| Setting | Name of |
|---|---|
| `fire`, `empty` and `reload` in `[sounds]` | A [sound](assets.md#sounds), without its folder and ending. Without one, it is silent. |
| `fire` and `reload` in `[actions]` | An action from [the file about the animations](models.md#a-file-about-the-animations) of the player. Without one, the player does not move. |

A melee weapon has only `fire`. Names have up to 32 small letters, digits, `-` and `_`.

## Give players a weapon

Nobody has a weapon until a [script](scripts.md) gives them one. This is one to pick up, `scripts/gun.luau`:

```luau
entity_type("gun", "A weapon that players take by touching it")
needs_shapes()
property("weapon", "pistol", "The file in the folder weapons, without its ending")

function touched(self, player)
	player_arm(player, get(self, "weapon"))
	remove(self)
end
```

A player has one weapon at a time. [`player_arm`](script-functions.md#player_arm) replaces the one from before, and its ammunition is gone. The new one is full and can fire at once, so a script that hands out weapons without a limit also hands out ammunition without a limit. The server reads the files when it starts. One with a mistake is left out. The log says why, and so does `isotope-editor compile-map`.

While players carry something, they can't fire or reload. A key that also [throws it](maps.md#things-to-push-and-carry) doesn't fire until it is pressed again.

## Ammunition on the screen

The bottom right of the screen shows what is in the magazine and the spare, such as "12 / 36". It is darker during a reload. A melee weapon shows nothing.

A [text of a script](scripts.md#players) at the bottom right moves up to make room.

## Hits

- A shot hits the first thing in its way: a player, or shapes of the map. What players see is what counts, [also with a slow connection](multiplayer-security.md#shots-at-what-a-player-saw).
- A [`breakable`](maps.md#things-that-break) breaks when it is hit, unless it has `shot false`.
- [Functions of scripts](scripts.md#your-first-script) hear of the rest: `shot` when a weapon hits shapes of the entity, and `player_hit` when one hits a player.
- A shot is heard up to 80 metres away, and a click or a reload up to 15.
- Players hear their own weapon and begin its action with the click, however slow the connection is. For that, their copy of the project needs the file of the weapon. Without it, they wait for the server, which always decides what a shot hits.

## Examples

`examples/test-level` has these weapons and the pistol from above, with models, sounds and actions, but builds them from scripts alone: one for each in `item-scripts`, and `scripts/weapons.luau` for what they do. They hang in the bunker of its map, behind the first player: E takes one and puts it back. Below the walkway of the yard is a range to try them, with a target that tells the damage of each hit.

A shotgun:

    kind = "bullets"
    model = "shotgun"
    damage = 5
    range = 40
    pellets = 8
    spread = 5
    seconds_between_shots = 0.9
    magazine = 8
    spare = 16
    max_spare = 64
    reload_seconds = 2.5
    sounds.fire = "shotgun-shot"

A crowbar, which goes on swinging:

    kind = "melee"
    model = "crowbar"
    damage = 20
    range = 1.2
    seconds_between_shots = 0.4
    automatic = true
    actions.fire = "swing"

A grenade that explodes after 3 seconds. The player has 5 and never reloads:

    kind = "thrown"
    model = "grenade"
    speed = 14
    bounces = true
    seconds_between_shots = 1
    magazine = 5
    actions.fire = "throw"

    [explosion]
    sound = "explosion"
    after = 3
    radius = 5
    damage = 100

## The rules of firing

- The game counts time in steps of 1/60 of a second, so it rounds all seconds to those.
- A weapon that is not automatic fires once for each press of the button. A press that comes a little too early counts as soon as the weapon can fire, if the button is still held.
- Firing an empty weapon reloads it if there is spare ammunition. Otherwise it clicks.
- Nothing stops a reload, and firing does nothing until it ends. What was left in the magazine is kept.

## Things that fly

Grenades and rockets fly from place to place, so the server moves them and everyone sees them. The kinds `projectile` and `thrown` launch them. A script can let things fly in the same way with [`launch`](script-functions.md#launch), but they do no damage and don't explode: what happens is up to the script.

- A thing flies with its front ahead, or tumbles if it bounces. The model is one from the folder `models`, without a skeleton, and gets the light of the place where it is. For hits, it is a box of 10 centimetres, whatever the model looks like.
- It hits walls, everything in the map that has shapes, and players. It passes through whoever launched it for the first quarter of a second. Later, they can be hit too.
- One that bounces loses speed each time until it lies on the floor. A lift takes it along, and it falls when what it lies on is gone.
- Water does not slow it down.
- It disappears outside the map, after a minute, or when 64 newer ones fly.
- A saved game keeps it, but not who launched it.
- If hundreds of things are near explosions in one step, only the nearest are hit.

An explosion does all of its damage in its middle and less the further away something is, until nothing is left at its radius. Whoever and whatever is behind a wall is safe. It pushes players and `pushable` things away, and breaks a `breakable`, which any other damage does too, unless its `shot` is false. Players near it see a flash and feel it shake, up to 4 times as far as its radius. Its sound is heard up to 100 metres away.

Players have no health yet, so damage does nothing to them but push.

## For programs

The crate is `weapons`. `Weapon::read` reads the file, `Gun` is the state of a weapon that a player has, and `Gun::step` moves it on by one tick. `directions` says where the pellets of a shot fly, from the tick and the number of the player. Server and client get the same results from the same input on every system.

A client uses this to go on with the player's own weapon without waiting for the server. `OwnGun::step` in `game_shared::protocol` goes on by one command, on both sides. With every snapshot, the client starts from the state that the server sent, and runs the commands that the server has not confirmed again. `Session::gun` has the result. The server says which command of the player caused a sound, so that the client can leave out what it has already played. If the server decided something else, the player hears that too, when the client learns of it.

`World::launch` in the crate `world` lets a `Projectile` fly. The logic of its `owner` asks for hits and ends with `World::take_flight_hit` and `World::take_flight_end`. After each step, `World::hits` lists who and what was hit, how much damage it was, and who launched it. The logic of an entity gets its own with `World::take_blow`, and `World::strike` and `World::strike_player` are for anything else that hits something.

A server does not send where things are, but the path of each from its last bounce on: `world::Path`. Clients calculate the rest. They show it a tenth of a second late, as they do with other players, so that they know of most bounces before they show them.
