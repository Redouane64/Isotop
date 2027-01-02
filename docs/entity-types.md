# Entity types

All types of entities that the engine brings, such as doors. [Map files](maps.md#entities) explains how to use them. This page is made from the code: `UPDATE_DOCS=1 cargo test -p isotope_editor --test references` writes it.

A map can set what is in the table of each type. Scripts on the server can also read what a type remembers. View scripts can read a value only if its description says so.

## breakable

Breaks into pieces when something activates or strikes it. It needs shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `touch` | `true` or `false` | `false` | Players break it by touching it |
| `struck` | `true` or `false` | `true` | A blow breaks it |
| `pieces` | one of the choices below | `""` | What it breaks into, and how that sounds |
| `target` | names of entities | none | What breaking it activates |

Choices of `pieces`:

- `""`: As its materials say, and stone for models
- `wood`: Boards and splinters
- `glass`: Shards
- `metal`: Sheets of metal
- `stone`: Lumps of stone

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `touched` | `true` or `false` | `false` | A player touches it |

## button

Activates others when a player touches or uses it. It needs shapes. Others can't activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `target` | names of entities | none | What it activates |
| `delay` | a number of at least 0, in seconds | `0` | Seconds until it does |
| `wait` | a number, in seconds | `1` | Seconds until it works again. If negative, it works only once |
| `touch` | `true` or `false` | `true` | Players start it by touching it |
| `use` | `true` or `false` | `false` | Players start it with the use key |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `ready` | a number | `0` | The step from which it works again |
| `due` | a number | `-1` | The step at which it activates others |
| `touched` | `true` or `false` | `false` | A player touches it |

## door

Opens when something activates it, and closes again. It needs shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `move` | 3 numbers, in metres | `0 0 2.5` | How far it goes, and which way |
| `speed` | a number from 0 to 36, in m/s | `2` | How fast it goes |
| `wait` | a number, in seconds | `3` | Seconds until it returns. If negative, it stays until it is activated again |
| `starts_away` | `true` or `false` | `false` | It is at the other place at first, and returns there |
| `touch` | `true` or `false` | `false` | Players start it by touching it |
| `use` | `true` or `false` | `false` | Players start it with the use key |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `begun` | `true` or `false` | `false` | It has been put at the other place |
| `away` | `true` or `false` | `false` | It is to leave where it was at first, or to stay away |
| `touched` | `true` or `false` | `false` | A player touches it |
| `held_until` | a number | `-1` | The last step for which something holds it at the other place |

## flow

Switches the forces and the water of the map that name it, such as wind, a conveyor or a river. Activating it turns them on or off. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `settle` | a number from 0 to 600, in seconds | `0` | How long the forces and the water that it switches take to change |
| `on` | `true` or `false` | `true` | Whether they move things |
| `strength` | a number from -1 to 1, in times | `1` | How strong they are while it is on, compared with what the map says. Less than 0 goes the other way |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `settled` | `true` or `false` | `false` | They have had a strength before |

## follower

Follows a train on its path, as a wagon does. All of them stop if one has no room. It needs shapes. Others can't activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `leader` | the name of an entity | none | The train, or another follower. Without one, it stays where it is |
| `distance` | a number from -1000 to 1000, in metres | `0` | How far behind its leader it is, along the path. 0 for as far as they are apart when it begins to follow. Negative to go in front |
| `axles` | a number from 0 to 100, in metres | `0` | How far apart its two axles are, which both stay on the path. 0 for that of its leader |
| `faces` | one of the choices below | `leader` | How it turns with the path |

Choices of `faces`:

- `leader`: Like its leader
- `nowhere`: Not at all
- `sides`: Only to the sides, and stays level
- `everywhere`: Also uphill and downhill

## lamp

Switches the lights of the map that name it. Activating it turns them on or off. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `on` | `true` or `false` | `true` | Whether it shines |
| `pattern` | a text | `z` | How bright it is while it is on, again and again: letters from `a` (dark) to `z` (as bright as the map says), ten for each second. `zzzazzaz` flickers |

## lever

Turns between two angles when a player uses it, and activates others. It needs shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `angle` | a number from -360 to 360, in degrees | `60` | How far it turns. Seen against its axis, such as from above, to the left, and negative angles to the right |
| `both_ways` | `true` or `false` | `false` | It turns away from the player who starts it. If false, always the same way |
| `speed` | a number from 0 to 680, in degrees/s | `180` | How fast it turns |
| `hinge` | a place: 3 numbers, in metres | `0 0 0` | A place in the map on the line that it turns around. With 0 0 0, an end of its longest side |
| `axis` | 3 numbers | `0 0 1` | The direction of the line that it turns around. Upright by default |
| `target` | names of entities | none | What it activates when it has turned |
| `tells_at` | one of the choices below | `both` | Where it activates others |
| `wait` | a number, in seconds | `-1` | Seconds until it returns. If negative, it stays until it is activated again |
| `touch` | `true` or `false` | `false` | Players start it by touching it |
| `use` | `true` or `false` | `true` | Players start it with the use key |

Choices of `tells_at`:

- `both`: At both ends
- `away`: Only when it is fully turned
- `home`: Only when it is back where the map puts it

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `turned` | a number | `0` | How far it is turned |
| `told` | `true` or `false` | `false` | The end where it was last is the other one |
| `away` | `true` or `false` | `false` | It is to leave where it was at first, or to stay away |
| `touched` | `true` or `false` | `false` | A player touches it |
| `held_until` | a number | `-1` | The last step for which something holds it at the other place |
| `turns_back` | `true` or `false` | `false` | It turns against `angle` this time |

## lift

Carries players to another place when something calls it, and returns. It needs shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `move` | 3 numbers, in metres | `0 0 3` | How far it goes, and which way |
| `speed` | a number from 0 to 36, in m/s | `2` | How fast it goes |
| `wait` | a number, in seconds | `3` | Seconds until it returns. If negative, it stays until it is activated again |
| `starts_away` | `true` or `false` | `false` | It is at the other place at first, and returns there |
| `touch` | `true` or `false` | `false` | Players start it by touching it |
| `use` | `true` or `false` | `false` | Players start it with the use key |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `begun` | `true` or `false` | `false` | It has been put at the other place |
| `away` | `true` or `false` | `false` | It is to leave where it was at first, or to stay away |
| `touched` | `true` or `false` | `false` | A player touches it |
| `held_until` | a number | `-1` | The last step for which something holds it at the other place |

## moving_light

A light that moves along with something, and casts no shadows. Activating it turns it on or off. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `origin` | a place: 3 numbers, in metres | `0 0 0` | Where the map puts it |
| `carrier` | the name of an entity | none | What takes it along, such as a door or a wagon. It needs shapes. Without one, the light stays where it is |
| `color` | a color: 3 numbers | `255 255 255` | Red, green and blue |
| `brightness` | a number from 0 to 100 | `1` | 1 shows a texture as it is, right next to the light |
| `radius` | a number from 0.1 to 50, in metres | `8` | Where its light ends |
| `cone` | a number from 0 to 170, in degrees | `0` | Angle of a spotlight, from edge to edge. 0 to shine all around |
| `toward` | a place: 3 numbers, in metres | `0 0 0` | The place that a spotlight points to, where the map puts both. It turns with the carrier |
| `on` | `true` or `false` | `true` | Whether it shines |

## music

Plays a file again and again for everyone. Activating it turns it on or off. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `track` | the name of a piece of music | `theme` | The file in the folder `music`, without its ending |
| `on` | `true` or `false` | `true` | Whether it plays |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `playing` | a text | none | The track that it plays |

## pushable

A thing that players push by walking against it, and pull with the use key. It needs shapes. Others can't activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `speed` | a number of at least 0, in m/s | `2.5` | How fast a player pushes it |
| `carry` | `true` or `false` | `false` | Players pick it up with the use key instead of pulling it. It must be at most 0.8 metres in each direction |
| `throw_action` | the name of an action | `throw` | The action of the game that throws it, by its name in the controls. Without that action, players can only set it down |
| `throw` | a number of at least 0, in m/s | `8` | How fast it flies when thrown |
| `floats` | `true` or `false` | `true` | It floats in water |
| `turns` | `true` or `false` | `false` | It turns freely: it falls over edges, rolls down stairs and tips over. In a game without such a simulation it stays upright |
| `use` | `true` or `false` | `true` | Players see that they can use it |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `velocity` | 3 numbers | `0 0 0` | In metres a second, relative to what it stands on |
| `pulled` | `true` or `false` | `false` | A player pulls it |
| `rest` | a number | `0` | For how many steps it has been lying still, up to 2 |
| `ground` | the name of an entity | none | What it lies on, unless that belongs to the map itself |
| `above` | 3 numbers | `0 0 0` | Where its middle would be if its ground were where the map puts that |

## random_sound

Plays a sound again and again after pauses of random length, each time at a random place in an area. Activating it turns it on or off. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers, in metres | `0 0 0` | The lowest corner of the area |
| `max` | a place: 3 numbers, in metres | `0 0 0` | The highest corner of the area |
| `sound` | the name of a sound | none | The file in the folder `sounds`, without its ending. Of several names with spaces between them, one is chosen each time |
| `distance` | a number from 0.1 to 1000, in metres | `22` | How far away it becomes silent |
| `least` | a number from 0.1 to 3600, in seconds | `5` | The shortest pause |
| `most` | a number from 0.1 to 3600, in seconds | `15` | The longest pause |
| `on` | `true` or `false` | `true` | Whether it plays |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `due` | a number | `-1` | The step at which it plays next |

## relay

Activates others some time after something activates it. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `target` | names of entities | none | What it activates |
| `delay` | a number of at least 0, in seconds | `0` | Seconds until it does |
| `wait` | a number, in seconds | `0` | Seconds until it works again. If negative, it works only once |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `ready` | a number | `0` | The step from which it works again |
| `due` | a number | `-1` | The step at which it activates others |

## rotor

Turns on and on, such as a fan. Activating it stops it or starts it again, with the wind that it switches. It needs shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `settle` | a number from 0 to 600, in seconds | `1` | How long the forces and the water that it switches take to change |
| `speed` | a number from 0 to 680, in degrees/s | `90` | How fast it turns |
| `center` | a place: 3 numbers, in metres | `0 0 0` | A place in the map on the line that it turns around. With 0 0 0, the middle of its shapes |
| `axis` | 3 numbers | `0 0 1` | The direction of the line that it turns around. Upright by default |
| `on` | `true` or `false` | `true` | Whether it turns at first |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `settled` | `true` or `false` | `false` | They have had a strength before |
| `turned` | a number | `0` | How far it is turned |
| `begun` | `true` or `false` | `false` | Its logic has run before |
| `turning` | `true` or `false` | `false` | It turns, or will soon |

## sound_area

What players hear as long as they are in an area: a sound all around them that goes on, an echo, or both. Activating it turns it off or on. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers, in metres | `0 0 0` | The lowest corner of the area |
| `max` | a place: 3 numbers, in metres | `0 0 0` | The highest corner of the area |
| `sound` | the name of a sound | none | The file in the folder `sounds`, without its ending. Empty for none |
| `volume` | a number from 0 to 1 | `1` | From 0 for silent to 1 for as loud as the file |
| `echo` | a number from 0 to 1 | `0` | How much everything else that is heard in it echoes: 0 for not at all, 1 for a huge hall |
| `fade` | a number from 0 to 60, in seconds | `1` | How long it takes to come, to go and to change |
| `on` | `true` or `false` | `true` | Whether it counts |

## sound_source

A sound that goes on without a pause, in its place or moving along with something. Activating it turns it on or off. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `origin` | a place: 3 numbers, in metres | `0 0 0` | Where it is heard, without a carrier |
| `carrier` | the name of an entity | none | What takes it along, such as a lift or a wagon. It needs shapes, and the sound comes from their middle |
| `sound` | the name of a sound | none | The file in the folder `sounds`, without its ending |
| `distance` | a number from 0.1 to 1000, in metres | `22` | How far away it becomes silent |
| `volume` | a number from 0 to 1 | `1` | From 0 for silent to 1 for as loud as the file |
| `fade` | a number from 0 to 60, in seconds | `0.5` | How long it takes to come, to go and to change |
| `on` | `true` or `false` | `true` | Whether it is heard |

## stop

A place where trains stop. It needs no shapes. Others can't activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `move` | 3 numbers, in metres | `0 0 0` | How far from where the map puts the train |
| `next` | the name of an entity of the type `stop` | none | The stop after this one. Without one, the train stays |
| `wait` | a number, in seconds | `0` | Seconds until the train goes on. If negative, it stays until it is activated |
| `target` | names of entities | none | What arriving here activates |
| `path` | the name of a path | none | For trains on this path, which need no `move` and `next` |
| `at` | a place: 3 numbers, in metres | `0 0 0` | A place near the path. The train stops beside it |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `distance` | a number | `0` | How far along the path it is |

## swinging_door

Swings open on a hinge when something activates it, and closes again. It needs shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `angle` | a number from -360 to 360, in degrees | `90` | How far it turns. Seen against its axis, such as from above, to the left, and negative angles to the right |
| `both_ways` | `true` or `false` | `true` | It turns away from the player who starts it. If false, always the same way |
| `speed` | a number from 0 to 680, in degrees/s | `180` | How fast it turns |
| `hinge` | a place: 3 numbers, in metres | `0 0 0` | A place in the map on the line that it turns around. With 0 0 0, an end of its longest side |
| `axis` | 3 numbers | `0 0 1` | The direction of the line that it turns around. Upright by default |
| `target` | names of entities | none | What it activates when it has turned |
| `tells_at` | one of the choices below | `both` | Where it activates others |
| `wait` | a number, in seconds | `3` | Seconds until it returns. If negative, it stays until it is activated again |
| `touch` | `true` or `false` | `false` | Players start it by touching it |
| `use` | `true` or `false` | `true` | Players start it with the use key |

Choices of `tells_at`:

- `both`: At both ends
- `away`: Only when it is fully turned
- `home`: Only when it is back where the map puts it

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `turned` | a number | `0` | How far it is turned |
| `told` | `true` or `false` | `false` | The end where it was last is the other one |
| `away` | `true` or `false` | `false` | It is to leave where it was at first, or to stay away |
| `touched` | `true` or `false` | `false` | A player touches it |
| `held_until` | a number | `-1` | The last step for which something holds it at the other place |
| `turns_back` | `true` or `false` | `false` | It turns against `angle` this time |

## teleporter

Puts players who enter an area somewhere else at once. Activating it turns it off or on. It needs no shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers, in metres | `0 0 0` | The lowest corner of the area |
| `max` | a place: 3 numbers, in metres | `0 0 0` | The highest corner of the area |
| `exit` | a place: 3 numbers, in metres | `0 0 0` | Where their feet arrive |
| `facing` | a direction: a number, in degrees | `0` | Where they look when they arrive |
| `turns` | `true` or `false` | `true` | They look along `facing` when they arrive. If false, they look where they did before |
| `keep_speed` | `true` or `false` | `false` | They go on as fast as before, and turn with their look. If false, they stand still |
| `on` | `true` or `false` | `true` | Whether it works |
| `target` | names of entities | none | What it activates when it puts someone elsewhere |

## train

Carries players from stop to stop. Activating it starts it, or lets it stay at the next stop. It needs shapes. Others can activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `first` | the name of an entity of the type `stop` | none | The stop it goes to first |
| `speed` | a number from 0 to 36, in m/s | `3` | How fast it goes |
| `runs` | `true` or `false` | `false` | Starts by itself |
| `path` | the name of a path | none | The path it follows, instead of going straight to its stops. With another one, it goes on along that as soon as all of it is where both are the same |
| `gain` | a number from 0.01 to 100, in m/s | `1` | How much faster it gets each second on its path, and how much slower |
| `faces` | one of the choices below | `everywhere` | How it turns with its path |
| `axles` | a number from 0 to 100, in metres | `0` | How far apart its two axles are, which both stay on the path. 0 for its middle alone |
| `ends` | one of the choices below | `stay` | What it does at the ends of a path that is not closed |

Choices of `faces`:

- `nowhere`: Not at all
- `sides`: Only to the sides, and stays level
- `everywhere`: Also uphill and downhill

Choices of `ends`:

- `stay`: Stays until it is activated, and then goes back
- `return`: Goes back by itself

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `begun` | `true` or `false` | `false` | Its logic has run before |
| `going` | `true` or `false` | `false` | It is to go on after the next stop |
| `travelling` | `true` or `false` | `false` | It is on its way, or will leave soon |
| `goal` | the name of an entity | none | The stop it goes to next |
| `rides` | a text | none | The path it is on, which is not `path` while it can't change to that yet |
| `place` | a number | `0` | How far along its path it is |
| `next` | a number | `0` | How far along its path the next stop is |
| `back` | `true` or `false` | `false` | It goes to the start of its path |

## trigger

Activates others when a player enters an area that nobody is in. It needs no shapes. Others can't activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `target` | names of entities | none | What it activates |
| `delay` | a number of at least 0, in seconds | `0` | Seconds until it does |
| `min` | a place: 3 numbers, in metres | `0 0 0` | The lowest corner of the area |
| `max` | a place: 3 numbers, in metres | `0 0 0` | The highest corner of the area |
| `wait` | a number, in seconds | `1` | Seconds until it works again. If negative, it works only once |
| `holds` | `true` or `false` | `false` | Doors, lifts and levers that it activates stay open as long as somebody is inside |
| `left` | names of entities | none | What it activates when nobody is inside any more |

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `ready` | a number | `0` | The step from which it works again |
| `due` | a number | `-1` | The step at which it activates others |
| `touched` | `true` or `false` | `false` | A player is in the area |
| `active` | `true` or `false` | `false` | It has reacted to whoever is inside |

## wheel

Turns while a player holds the use key, and activates others when it is fully turned. It needs shapes. Others can't activate it.

| Setting | Value | Default | Description |
| --- | --- | --- | --- |
| `angle` | a number, in degrees | `360` | How far it turns until it is fully turned. Seen against its axis, such as from above, to the left, and negative angles to the right |
| `speed` | a number from 0 to 680, in degrees/s | `180` | How fast it turns |
| `center` | a place: 3 numbers, in metres | `0 0 0` | A place in the map on the line that it turns around. With 0 0 0, the middle of its shapes |
| `axis` | 3 numbers | `0 0 1` | The direction of the line that it turns around. Upright by default |
| `target` | names of entities | none | What it activates when it has turned |
| `tells_at` | one of the choices below | `away` | Where it activates others |
| `wait` | a number, in seconds | `-1` | Seconds until it turns back after players let go. If negative, it stays, and turns back when it is fully turned and used again |
| `use` | `true` or `false` | `true` | Players turn it with the use key |

Choices of `tells_at`:

- `both`: At both ends
- `away`: Only when it is fully turned
- `home`: Only when it is back where the map puts it

It remembers:

| Name | Value | At first | Description |
| --- | --- | --- | --- |
| `turned` | a number | `0` | How far it is turned |
| `told` | `true` or `false` | `false` | The end where it was last is the other one |
| `held` | `true` or `false` | `false` | A player holds it |
| `away` | `true` or `false` | `true` | Holding it turns it away from where it was first |
