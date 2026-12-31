# Weapons

**Weapons can't be used in a game yet.** The engine can read the files that this page describes and has the rules of firing, but the game does not run them. [Issue 38](https://github.com/Redouane64/Isotop/issues/38) has what is missing.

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
| `radius` | How far the explosion reaches in metres, from 0.1 to 50 | Required |
| `damage` | What it does in its middle, from 0 to 1000 | Required |

Something in the file must do damage.

| Setting | Name of |
|---|---|
| `fire`, `empty` and `reload` in `[sounds]` | A [sound](assets.md#sounds), without its folder and ending. Without one, it is silent. |
| `fire` and `reload` in `[actions]` | An action from [the file about the animations](models.md#a-file-about-the-animations) of the player. Without one, the player does not move. |

A melee weapon has only `fire`. Names have up to 32 small letters, digits, `-` and `_`.

## Examples

`examples/test-level/weapons` has these weapons and the pistol from above, with models, sounds and actions.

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
    after = 3
    radius = 5
    damage = 100

## The rules of firing

- The game counts time in steps of 1/60 of a second, so it rounds all seconds to those.
- A weapon that is not automatic fires once for each press of the button. A press that comes a little too early counts as soon as the weapon can fire, if the button is still held.
- Firing an empty weapon reloads it if there is spare ammunition. Otherwise it clicks.
- Nothing stops a reload, and firing does nothing until it ends. What was left in the magazine is kept.

## For programs

The crate is `weapons`. `Weapon::read` reads the file, `Gun` is the state of a weapon that a player has, and `Gun::step` moves it on by one tick. `directions` says where the pellets of a shot fly, from the tick and the number of the player. Server and client get the same results from the same input on every system, so a client can show a shot before the server confirms it.
