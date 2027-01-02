# Structure of a saved game

What is in the file of a [saved game](saves.md), for whoever wants to read one with another program or changes what it holds. This page is made from the code: `UPDATE_DOCS=1 cargo test -p save_format` writes it.

[Info](#info) is what a list of saved games shows, and [State](#state) is the game itself. Each is a value in [CBOR](https://www.rfc-editor.org/rfc/rfc8949), with a text as the name of everything in it. `crates/saves/src/file.rs` describes what is around them in the file, such as the format number and the checksums.

- **Units:** lengths are in metres, angles in radians, and times in ticks, of which 60 make a second. A time at which something happened counts from the beginning of the map. Speeds of what moves by itself are for one tick, and all others for one second. Where it is different, the description says so.
- **Three numbers** for a place or a direction go east, north and up. Four for a turn are a quaternion, with the real part last.
- **Numbers** that don't have to be whole are always floating point numbers of 2, 4 or 8 bytes, and can be infinite.
- **Left out:** a value that equals what is under "Without it" is not in the file. One that is required always is. Names that nobody knows are skipped.
- **Entities** are numbers: the position in the list of entities in [State](#state), from 0. A number beyond the list is an entity that was removed.
- **Players** are the position in the list of players, from 0, or the text `"left"` for someone who doesn't play any more.
- **A choice** is a map with one name and its value, such as `{"place": [1.0, 2.0, 0.5]}` for a [Carrier](#carrier). One of several words is only a text.

## Info

What can be read without the rest of the file.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `project` | text | required | The name of the project. |
| `project_version` | text | required | The version of the project. |
| `engine` | text | required | The version of Isotope that saved it. Only for people: the format decides who can read it. |
| `map` | text | required | The path of the map in the project, or the name of a built-in one. |
| `saved` | whole number up to 18446744073709551615 | required | When it was saved, in milliseconds since the beginning of 1970. |
| `played` | whole number up to 18446744073709551615 | `0` | How long it was played, in milliseconds. |
| `picture` | [Picture](#picture), or null | `null` | What the player saw. |
| `kept` | value (yes or no, precise number, text, 3 x number, or {"entity": entity, or null}) by name | `{}` | What scripts `keep`. None of them is an entity. |

## Picture

A small picture.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `width` | whole number up to 4294967295 | required | In pixels. |
| `height` | whole number up to 4294967295 | required | In pixels. |
| `pixels` | bytes | required | Red, green and blue of each pixel in sRGB, row by row from the top left. |

## State

A game that goes on. The list of entities has an order, and everything refers to an entity by its position there, from 0. Whatever is not in it was removed, and each of those has a number of its own beyond the list, also if only one thing refers to it.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `map` | [Map](#map) | required | The map as it was. |
| `types` | list of [Type](#type) | `[]` | The types of the entities. |
| `entities` | list of [Entity](#entity) | `[]` | The oldest first. |
| `world` | [World](#world) | required | What belongs to no entity. |
| `players` | list of [Player](#player) | `[]` | Who played. The present Isotope saves at most one. |
| `bodies` | list of [Body](#body), left out if damaged | `[]` | Who has fallen, and what was left behind. The oldest first. |

## Map

What is needed to compare the map with the present one.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `checksum` | whole number up to 18446744073709551615 | `0` | Of its file. If it is the same, so is the map. |
| `saves` | whole number up to 4294967295 | `0` | The number for saved games that its author gave it. |
| `entities` | list of [MapEntity](#mapentity) | `[]` | Every entity that it had at the beginning, in its order. |

## MapEntity

How an entity of the map can be recognized: by its type and name, or else by its type and checksum. Several that are alike count in their order.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `kind` | whole number up to 4294967295 | required | The position of its type in the list of types. |
| `name` | text | `""` | The name that the map gave it. |
| `checksum` | whole number up to 18446744073709551615 | `0` | Of everything that the map says about it, if it has no name. |
| `entity` | entity | required | What became of it. |

## Type

A type of entities.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `name` | text | required | Its name. |
| `properties` | list of text | `[]` | The names of its properties. |

## Entity

An entity that is there.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `kind` | whole number up to 4294967295 | required | The position of its type in the list of types. |
| `name` | text | `""` | Its name. |
| `values` | list of value (yes or no, precise number, text, 3 x number, or {"entity": entity, or null}) | `[]` | The value of each property, in the order of its type. |
| `shapes` | [Shapes](#shapes), or null | `null` | If the map gave it shapes. |
| `starts` | yes or no | `false` | Whether its logic has not run yet. |
| `activated` | yes or no | `false` | Something activated it, and its logic doesn't know yet. |
| `pressed` | yes or no | `false` | Someone pressed it, and its logic doesn't know yet. |
| `released` | yes or no | `false` | Someone let it go, and its logic doesn't know yet. |
| `user` | player or "left", or null | `null` | Who used or touched it last. |
| `blocked` | yes or no | `false` | Something was in its way, and its logic doesn't know yet. |
| `changed` | yes or no | `false` | Another entity changed a property, and its logic doesn't know yet. |
| `arrived` | [Motion](#motion), or null | `null` | The movement that its logic has already seen at its end. |
| `touching` | list of player or "left" | `[]` | Who touched it at the last step, so that only others are news. |
| `riding` | list of player or "left" | `[]` | Who stood on it at the last step. |
| `strikes` | list of [Strike](#strike) | `[]` | Who struck it, as far as its logic doesn't know. |
| `blow_strength` | number | `0.0` | How strong all blows together were. |
| `blow_push` | 3 x number | `[0.0, 0.0, 0.0]` | Where all blows together push it. |
| `unheard` | whole number up to 4294967295 | `0` | How many of the last messages it has not heard. |
| `hits` | list of [Hit](#hit) | `[]` | What something hit that it launched, as far as its logic doesn't know. |
| `ends` | list of [End](#end) | `[]` | What it launched and is gone, as far as its logic doesn't know. |

## Shapes

What the shapes of an entity do. Which ones they are, the map knows.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `motion` | [Motion](#motion) | required | Where they are, and how they move. |
| `jumped` | yes or no | `false` | They have just got to where they are, without a way. |
| `hidden` | yes or no | `false` | Nobody sees them. |
| `solid` | yes or no | `true` | They can be touched. |
| `blocked` | yes or no | `false` | Something was in their way at the last step. |
| `loose` | yes or no | `false` | They can be pushed. |
| `carried_by` | player or "left", or null | `null` | Who carries them. |
| `free` | [Free](#free), or null | `null` | How they fall, turn and slide, if they do that by themselves. |
| `pressed` | whole number up to 4294967295, or null | `null` | When someone last pushed down what can be pressed. |
| `follows` | [Follows](#follows), or null | `null` | Whom they follow along a path. |

## Motion

A movement. Everything about it is known when it begins. One of these:

| Name | Kind | Description |
| --- | --- | --- |
| `still` | [Pose](#pose) | It stays. |
| `line` | [Line](#line) | On a straight line at an even speed. |
| `turn` | [Turn](#turn) | Around an axis at an even speed. |
| `follow` | [Follow](#follow) | Along a path of the map. |
| `tumble` | [Tumble](#tumble) | On a straight line, and turning meanwhile. |
| `broken` | [Broken](#broken) | It has broken and is gone. |

## Pose

How far shapes are from where the map puts them.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `place` | 3 x number | `[0.0, 0.0, 0.0]` | How far they are moved. |
| `turn` | 4 x number | `[0.0, 0.0, 0.0, 1.0]` | How they are turned around the pivot. |
| `pivot` | 3 x number | `[0.0, 0.0, 0.0]` | A place in the map, before they are moved. |

## Line

On a straight line at an even speed.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `from` | [Pose](#pose) | required | At the start. |
| `to` | 3 x number | required | Its place at the end. |
| `start` | whole number up to 4294967295 | required | When it starts. |
| `ticks` | whole number up to 4294967295 | required | How long it takes. |

## Turn

Around an axis at an even speed.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `base` | [Pose](#pose) | required | At the angle 0. It turns around the pivot. |
| `axis` | 3 x number | required | 1 long. Seen against it, angles go to the left. |
| `from` | number | required | The angle at the start. |
| `to` | number | required | The angle at the end, or infinite. |
| `start` | whole number up to 4294967295 | required | When it starts. |
| `speed` | number | required | For each tick. |

## Follow

Along a path of the map. It gets faster evenly, and slows down in time.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `path` | text | required | The name of the path. |
| `home` | precise number | `0.0` | The distance on the path `home_path` that belongs to where the map puts it. |
| `home_path` | text, or null | `null` | The name of the path that it was on first. Without one, it is still there. |
| `from` | precise number | required | The distance on the path at the start. |
| `to` | precise number | required | The distance at the end, or infinite. |
| `start` | whole number up to 4294967295 | required | When it starts. |
| `enter` | number | required | How fast it is at the start, for each tick. |
| `speed` | number | required | The fastest that it gets. |
| `gain` | number | required | How much faster or slower it gets in a tick. |
| `axles` | number | `0.0` | How far apart the two places are that touch the path. |
| `faces` | [Faces](#faces) | `"nowhere"` | How it turns with the path. |

## Faces

How something turns with its path. One of these words:

| Word | Description |
| --- | --- |
| `nowhere` | Not at all. |
| `sides` | Only to the sides, and stays level. |
| `everywhere` | Also uphill and downhill. |

## Tumble

On a straight line, and turning meanwhile.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `from` | [Pose](#pose) | required | At the start. |
| `to` | 3 x number | required | Its place at the end. |
| `turn` | 4 x number | required | How it is turned at the end. |
| `start` | whole number up to 4294967295 | required | When it starts. |
| `ticks` | whole number up to 4294967295 | required | How long it takes. |

## Broken

It has broken and is gone.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `pose` | [Pose](#pose) | required | Where that was. |
| `tick` | whole number up to 4294967295 | required | When that was. |

## Free

How something moves that turns and falls freely.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `velocity` | 3 x number | `[0.0, 0.0, 0.0]` | Metres per second. |
| `spin` | 3 x number | `[0.0, 0.0, 0.0]` | Around this direction, as many radians per second as it is long. |
| `floats` | yes or no | `false` | It is in water. |
| `rests` | yes or no | `false` | It lies still. |

## Follows

How something follows another one along its path.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `leader` | entity | required | The one in front. |
| `distance` | precise number | `0.0` | How far behind, along the path. 0 for as far as they were apart. |
| `axles` | number, or null | `null` | How far apart the two places are that touch the path, if not as for the leader. |
| `faces` | [Faces](#faces), or null | `null` | How it turns with the path, if not as the leader. |
| `spot` | [Spot](#spot), or null | `null` | Where it is, once the leader is on a path. |

## Spot

Where something is on the path of its leader.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `path` | text | required | The name of the path. |
| `home` | precise number | `0.0` | The distance on the path `home_path` that belongs to where the map puts it. |
| `home_path` | text, or null | `null` | The name of the path that it was on first. Without one, it is still there. |
| `behind` | precise number | required | How far behind the leader it stays. |

## Strike

A blow that someone gave an entity.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `by` | player or "left", or null | `null` | Who did it, if a player did. |
| `strength` | number | required | How strong it was. |

## Hit

What something hit that flew.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `flight` | whole number up to 4294967295 | required | The number of what flew. |
| `place` | 3 x number | required | Where that was. |
| `entity` | entity, or null | `null` | The entity that it hit. |
| `player` | player or "left", or null | `null` | The player whom it hit. |

## End

Something that flew and is gone.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `flight` | whole number up to 4294967295 | required | The number of what flew. |
| `place` | 3 x number | required | Where it ended. |

## World

What belongs to no entity.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `ticks` | whole number up to 18446744073709551615 | required | How long the map has run. |
| `random` | whole number up to 18446744073709551615 | `0` | What the next random numbers are made from. |
| `music` | list of [Music](#music) | `[]` | The music that entities play. The last one is heard. |
| `shines` | list of [Shine](#shine) | `[]` | How entities switch the lights of the map that belong to them. |
| `strengths` | list of [Strength](#strength) | `[]` | How strong the forces and currents are that entities switch. |
| `lights` | list of [Light](#light), left out if damaged | `[]` | Lights that move. |
| `sounds` | list of [Sound](#sound), left out if damaged | `[]` | Sounds that go on. |
| `areas` | list of [Area](#area), left out if damaged | `[]` | Areas with a sound or an echo. |
| `texts` | list of [Text](#text), left out if damaged | `[]` | What everyone has on the screen. |
| `messages` | list of [Message](#message) | `[]` | What scripts told each other, and somebody has not heard. |
| `flights` | list of [Flight](#flight) | `[]` | What flies. The oldest first. |
| `next_flight` | whole number up to 4294967295 | `0` | The number that the next one gets. |

## Music

Music that an entity plays.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `entity` | entity | required | Who plays it. |
| `track` | text | required | Its name. |

## Shine

How the lights of an entity shine.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `entity` | entity | required | Whose lights they are. |
| `letters` | text | required | 10 for each second, from `a` for dark to `z` for twice as bright. |

## Strength

How strong the forces and currents of an entity are.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `entity` | entity | required | Whose they are. |
| `from` | number | required | At the start. 1 is as the map says. |
| `to` | number | required | At the end. |
| `start` | whole number up to 4294967295 | `0` | When it starts to change. |
| `ticks` | whole number up to 65535 | `0` | How long it takes. |

## Light

A light that moves.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `owner` | [Owner](#owner) | required | Who has it. |
| `carrier` | [Carrier](#carrier) | required | What it goes along with. |
| `since` | whole number up to 4294967295 | required | Since when. |
| `color` | 3 x whole number up to 255 | required | Red, green and blue in sRGB. |
| `brightness` | number | required | 1 shows a texture as it is, right next to the light. |
| `radius` | number | required | How far away it ends. |
| `offset` | 3 x number | `[0.0, 0.0, 0.0]` | Seen from its carrier. |
| `beam` | [Beam](#beam), or null | `null` | Without one, it shines in all directions. |

## Owner

Who has a light or a sound. One of these:

| Name | Kind | Description |
| --- | --- | --- |
| `player` | player or "left" | A player. |
| `entity` | entity | An entity. |

## Carrier

What a light or a sound goes along with. One of these:

| Name | Kind | Description |
| --- | --- | --- |
| `player` | player or "left" | A player. |
| `entity` | entity | The shapes of an entity. |
| `place` | 3 x number | Nothing. It stays here. |

## Beam

Where a light shines.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `angle` | number | required | From edge to edge, in degrees. |
| `direction` | 3 x number | required | Where it points. |

## Sound

A sound that goes on.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `owner` | [Owner](#owner) | required | Who has it. |
| `carrier` | [Carrier](#carrier) | required | What it goes along with. |
| `name` | text | required | Its name. |
| `range` | number | required | How far away it is heard. |
| `volume` | number | required | 1 is as loud as the file. |
| `fade` | number | required | How long it takes to begin and to end, in seconds. |

## Area

An area with a sound or an echo.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `entity` | entity | required | Whose it is. |
| `corners` | 2 x 3 x number | required | Two corners that lie opposite. |
| `sound` | text, or null | `null` | The name of its sound. |
| `volume` | number | required | 1 is as loud as the file. |
| `echo` | number | required | From 0 to 1. |
| `fade` | number | required | How long it takes to begin and to end, in seconds. |

## Text

A text that stays on the screen.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `place` | [ScreenPlace](#screenplace) | required | Where it is. |
| `text` | text | required | What it says. |

## ScreenPlace

Where on the screen a text is. One of these words:

| Word | Description |
| --- | --- |
| `top left` | In the corner. |
| `top` | In the middle of the upper edge. |
| `top right` | In the corner. |
| `bottom left` | In the corner. |
| `bottom` | In the middle of the lower edge. |
| `bottom right` | In the corner. |

## Message

What scripts tell each other.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `name` | text | required | Its name. |
| `values` | list of [Detail](#detail) | `[]` | What comes with it. |

## Detail

Something that comes with a message. One of these:

| Name | Kind | Description |
| --- | --- | --- |
| `player` | player or "left" | A player. |
| `value` | value (yes or no, precise number, text, 3 x number, or {"entity": entity, or null}) | Anything else. |

## Flight

Something that flies.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `number` | whole number up to 4294967295 | required | Its number. Later ones have higher ones. |
| `model` | text | required | The name of its model. |
| `position` | 3 x number | required | Where it began. |
| `velocity` | 3 x number | required | How fast it was there. |
| `by` | player or "left", or null | `null` | The player who launched it. |
| `owner` | entity, or null | `null` | The entity that hears what becomes of it. |
| `falls` | yes or no | `false` | It falls. |
| `bounces` | yes or no | `false` | It bounces. |
| `after_ticks` | whole number up to 4294967295, or null | `null` | How long it flies at most. |
| `from` | 3 x number | required | Where the present part of its way began. |
| `from_velocity` | 3 x number | required | How fast it was there. |
| `fall` | number | required | How much it falls there, from 0 to 1. |
| `start` | whole number up to 4294967295 | required | When that was. |
| `part` | whole number up to 255 | `0` | Goes up with each part, and begins again after 255. |
| `since` | whole number up to 4294967295 | required | When it was launched. |
| `rests` | yes or no | `false` | It lies still. |

## Player

Someone who plays.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `position` | 3 x number | required | Where their feet are. |
| `velocity` | 3 x number | `[0.0, 0.0, 0.0]` | How fast they are. |
| `yaw` | number | `0.0` | Where they look, to the left of east. |
| `pitch` | number | `0.0` | Where they look, upwards. |
| `walk` | 2 x whole number from -128 to 127 | `[0, 0]` | How they walk, ahead and to the right, as far as -127 to 127. |
| `on_ground` | yes or no | `false` | They stand on something. |
| `ducked` | yes or no | `false` | They crouch. |
| `jump_held` | yes or no | `false` | They hold the key to jump. |
| `off_ladder` | yes or no | `false` | They have left a ladder, and get on it again once they have let go. |
| `use_held` | yes or no | `false` | They hold the key to use something. |
| `uses` | entity, or null | `null` | What they use. |
| `holds` | text, or null | `null` | The name of what they hold. |
| `item` | [Item](#item), or null | `null` | What the script of an item remembers. |
| `controls` | [Control](#control), or null | `null` | What they control. |
| `texts` | list of [Text](#text), left out if damaged | `[]` | What only they have on the screen. |

## Item

What the script of an item remembers.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `name` | text | required | The name of the item. |
| `values` | number by name | `{}` | Its numbers by their names. |
| `tilt_up` | number | `0.0` | How far it is turned upwards. |
| `tilt_left` | number | `0.0` | How far it is turned to the left. |
| `age` | whole number up to 4294967295 | `0` | For how many ticks they hold it. |
| `late` | whole number up to 255 | `0` | How many steps of its script are still to come. |
| `held` | list of text | `[]` | The names of the actions that they hold. |
| `blocked` | list of text | `[]` | Of those that don't count until they let go of them. |

## Control

What a player controls instead of themselves.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `entity` | entity | required | What it is. |
| `camera` | 3 x number, or null | `null` | Where they see from, as if its shapes were where the map puts them. |
| `limits` | [Limits](#limits), or null | `null` | How far they can look around. |
| `before` | 2 x number, or null | `null` | Where they looked before: to the left of east, and upwards. |

## Limits

How far someone can look around.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `yaw` | number | required | The middle, to the left of east. |
| `pitch` | number | required | The middle, upwards. |
| `aside` | number | required | How far to each side. |
| `upward` | number | required | How far up and down. |

## Body

Someone who has fallen, or a body that was left behind.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `is_player` | yes or no | `false` | It is the player. Otherwise it was left behind. |
| `left` | whole number up to 4294967295 | `0` | How long one that was left behind stays. |
| `parts` | list of [BodyPart](#bodypart) | required | Each after the one that it hangs on. |

## BodyPart

A part of a body.

| Name | Kind | Without it | Description |
| --- | --- | --- | --- |
| `position` | 3 x number | required | Where its middle is. |
| `turn` | 4 x number | `[0.0, 0.0, 0.0, 1.0]` | How it is turned. |
| `velocity` | 3 x number | `[0.0, 0.0, 0.0]` | Metres per second. |
| `spin` | 3 x number | `[0.0, 0.0, 0.0]` | Around this direction, as many radians per second as it is long. |
