# Map statements

All statements of a map and their values. [Map files](maps.md) explains how to use them. This page is made from the code: `UPDATE_DOCS=1 cargo test -p isotope_editor --test references` writes it.

A value with the same name as its statement has no name of its own in a line: what belongs to it comes right after the statement. The values of an `entity` depend on [its type](entity-types.md).

## ambient

Light that reaches everywhere, also into every shadow. A little is enough.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `ambient` | a color: 3 numbers from 0 to 255 | required | Its color. The brighter the color, the stronger the light. |

## light

A lamp. It can't be seen itself, only the light that it gives.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `at` | a place: 3 numbers from -1000 to 1000, in metres | required | Where the lamp is. It must not be inside a shape. |
| `color` | a color: 3 numbers from 0 to 255 | `255 255 255` | The color of its light. |
| `brightness` | a number from 0 to 100 | `1` | How strong its light is. 1 shows a texture as it is, right next to the lamp. Rooms often need 2 to 10. |
| `radius` | a number from 0.01 to 1000, in metres | required | How far away its light ends. |
| `size` | a number from 0 to 10, in metres | `0.1` | The radius of the ball that shines. A larger one has softer shadows. |
| `toward` | a place: 3 numbers from -1000 to 1000, in metres | it shines in all directions | Makes it a spotlight that points to this place. |
| `cone` | a number from 1 to 180, in degrees | `60` | How wide a spotlight is, from edge to edge. Only a light with `toward` can have it. |
| `entity` | a text | always shines the same | The name of the entity that can change this light while the game runs, such as a lamp. |

## sky

Light from above, wherever the map is open, and what the sky looks like.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `color` | a color: 3 numbers from 0 to 255 | `255 255 255` | The color of its light. |
| `brightness` | a number from 0 to 100 | `1` | How strong its light is. |
| `top` | a color: 3 numbers from 0 to 255 | made from `color` | The color that players see straight above. It doesn't change the light. |
| `horizon` | a color: 3 numbers from 0 to 255 | made from `color` | The color that players see at the horizon. It doesn't change the light. |
| `texture` | the name of a material | no picture | A picture that goes around the horizon, such as mountains and clouds. |

## sun

Light from one direction, wherever the map is open to it.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `direction` | 3 numbers from -1000 to 1000 | required | The way the light goes. The last number is negative if the sun is above. Only the direction counts, not how long it is. |
| `color` | a color: 3 numbers from 0 to 255 | `255 255 255` | The color of its light. |
| `brightness` | a number from 0 to 100 | `1` | How strong its light is. |

## spawn

Where players start. A map needs at least one.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `at` | a place: 3 numbers from -1000 to 1000, in metres | required | Where the feet of the player go. A standing player must fit there, with a floor somewhere below. |
| `facing` | a direction: a number from -360 to 360, in degrees | `0` | Where the player looks at first. |

## box

A solid block, such as a wall or a floor.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers: west, south and below. Each must be lower than the one of max. |
| `max` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers: east, north and above. |
| `texture` | the name of a material | required | The material or texture on all sides that have none of their own. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. It replaces `fit`. |
| `tile-v` | a number from 0.01 to 1000, in metres | the same as `tile` | How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`. |
| `fit` | nothing, its name is enough | off | Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`. |
| `shift` | 2 numbers, in copies | `0 0` | Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it. |
| `turn` | a number from -360 to 360, in degrees | `0` | Turns the shape around its middle, counter-clockwise seen from above. |
| `pitch` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +x side goes down. |
| `roll` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +y side goes up. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this shape belongs to, such as a door. It moves with that entity. |
| `shadow` | nothing, its name is enough | blocks light only if it belongs to no entity | Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens. |
| `unseen` | nothing, its name is enough | drawn with its texture | Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges. |
| `on` | 2 words, several times | | The material or texture of a single side: the side, such as `+z`, and a name. |
| `tile-on` | 2 words, several times | | How many metres one copy of the texture covers on a single side: the side and a number. |
| `shift-on` | 3 words, several times | | Moves the texture on a single side: the side and two numbers, as for `shift`. |

## wedge

A block with a slope, such as a ramp or a sloped ceiling.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers: west, south and below. Each must be lower than the one of max. |
| `max` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers: east, north and above. |
| `texture` | the name of a material | required | The material or texture on all sides that have none of their own. |
| `rises` | one of the choices below | a wedge needs either `rises` or `drops` | Where the ramp gets higher. It replaces `drops`. |
| `drops` | one of the choices below | a wedge needs either `rises` or `drops` | Where the ceiling gets lower, for a slope below. It replaces `rises`. |
| `smooth` | nothing, its name is enough | off | Lets light show the slope as a quarter of a pipe, for rounding an edge. It replaces `sharp`. |
| `sharp` | nothing, its name is enough | off | Lets light show the slope as flat, as it does anyway without `smooth`. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. It replaces `fit`. |
| `tile-v` | a number from 0.01 to 1000, in metres | the same as `tile` | How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`. |
| `fit` | nothing, its name is enough | off | Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`. |
| `shift` | 2 numbers, in copies | `0 0` | Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it. |
| `turn` | a number from -360 to 360, in degrees | `0` | Turns the shape around its middle, counter-clockwise seen from above. |
| `pitch` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +x side goes down. |
| `roll` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +y side goes up. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this shape belongs to, such as a door. It moves with that entity. |
| `shadow` | nothing, its name is enough | blocks light only if it belongs to no entity | Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens. |
| `unseen` | nothing, its name is enough | drawn with its texture | Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges. |
| `on` | 2 words, several times | | The material or texture of a single side: the side, such as `+z`, and a name. |
| `tile-on` | 2 words, several times | | How many metres one copy of the texture covers on a single side: the side and a number. |
| `shift-on` | 3 words, several times | | Moves the texture on a single side: the side and two numbers, as for `shift`. |

Choices of `rises`:

- `+x`: It gets higher towards the east.
- `-x`: It gets higher towards the west.
- `+y`: It gets higher towards the north.
- `-y`: It gets higher towards the south.

Choices of `drops`:

- `+x`: It gets lower towards the east.
- `-x`: It gets lower towards the west.
- `+y`: It gets lower towards the north.
- `-y`: It gets lower towards the south.

## cylinder

A pillar, pipe or cone that fills the box between min and max.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers: west, south and below. Each must be lower than the one of max. |
| `max` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers: east, north and above. |
| `texture` | the name of a material | required | The material or texture on all sides that have none of their own. |
| `along` | one of the choices below | `z` | The way it is long. |
| `sides` | a whole number from 3 to 30 | `12` | How many flat sides go around it. |
| `top` | a number from 0 to 1 | `1` | How wide the end with the higher coordinate is, compared with the other end. 0 is a tip. |
| `smooth` | nothing, its name is enough | round if each side turns by 45 degrees or less, and flat otherwise | Lets light show it as round. It replaces `sharp`. |
| `sharp` | nothing, its name is enough | round if each side turns by 45 degrees or less, and flat otherwise | Lets light show each side as flat. It replaces `smooth`. |
| `wrap` | a whole number from 1 to 1000 | as many as `tile` gives | How many copies of the texture fit around the curve. It replaces `fit`. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. It replaces `fit`. |
| `tile-v` | a number from 0.01 to 1000, in metres | the same as `tile` | How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`. |
| `fit` | nothing, its name is enough | off | Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`. |
| `shift` | 2 numbers, in copies | `0 0` | Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it. |
| `turn` | a number from -360 to 360, in degrees | `0` | Turns the shape around its middle, counter-clockwise seen from above. |
| `pitch` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +x side goes down. |
| `roll` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +y side goes up. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this shape belongs to, such as a door. It moves with that entity. |
| `shadow` | nothing, its name is enough | blocks light only if it belongs to no entity | Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens. |
| `unseen` | nothing, its name is enough | drawn with its texture | Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges. |

Choices of `along`:

- `x`: It lies, from west to east.
- `y`: It lies, from south to north.
- `z`: It stands upright.

## arch

A bent wall, a vault or a ring. The box between min and max goes around the whole ring, also if only a part of it is there.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers: west, south and below. Each must be lower than the one of max. |
| `max` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers: east, north and above. |
| `texture` | the name of a material | required | The material or texture on all sides that have none of their own. |
| `along` | one of the choices below | `z` | The way it is long. |
| `from` | a number from -360 to 360, in degrees | required | The angle where it begins. If it stands, 0 is east and 90 is north. If it lies, 90 is up. |
| `to` | a number from -360 to 360, in degrees | required | The angle where it ends, 1 to 360 degrees more than `from`. |
| `thickness` | a number from 0.001 to 1000, in metres | required | How thick it is, from the inside to the outside. It must be less than half of the box. |
| `sides` | a whole number from 3 to 30 | `12` | How many flat sides go along the part of the ring that is there. |
| `smooth` | nothing, its name is enough | round if each side turns by 45 degrees or less, and flat otherwise | Lets light show it as round. It replaces `sharp`. |
| `sharp` | nothing, its name is enough | round if each side turns by 45 degrees or less, and flat otherwise | Lets light show each side as flat. It replaces `smooth`. |
| `wrap` | a whole number from 1 to 1000 | as many as `tile` gives | How many copies of the texture fit around the curve. It replaces `fit`. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. It replaces `fit`. |
| `tile-v` | a number from 0.01 to 1000, in metres | the same as `tile` | How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`. |
| `fit` | nothing, its name is enough | off | Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`. |
| `shift` | 2 numbers, in copies | `0 0` | Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it. |
| `turn` | a number from -360 to 360, in degrees | `0` | Turns the shape around its middle, counter-clockwise seen from above. |
| `pitch` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +x side goes down. |
| `roll` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +y side goes up. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this shape belongs to, such as a door. It moves with that entity. |
| `shadow` | nothing, its name is enough | blocks light only if it belongs to no entity | Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens. |
| `unseen` | nothing, its name is enough | drawn with its texture | Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges. |

Choices of `along`:

- `x`: It lies, from west to east.
- `y`: It lies, from south to north.
- `z`: It stands upright.

## sphere

A ball that fills the box between min and max.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers: west, south and below. Each must be lower than the one of max. |
| `max` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers: east, north and above. |
| `texture` | the name of a material | required | The material or texture on all sides that have none of their own. |
| `sides` | a whole number from 3 to 30 | `12` | How many flat sides go around it. |
| `smooth` | nothing, its name is enough | round if each side turns by 45 degrees or less, and flat otherwise | Lets light show it as round. It replaces `sharp`. |
| `sharp` | nothing, its name is enough | round if each side turns by 45 degrees or less, and flat otherwise | Lets light show each side as flat. It replaces `smooth`. |
| `wrap` | a whole number from 1 to 1000 | as many as `tile` gives | How many copies of the texture fit around the curve. It replaces `fit`. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. It replaces `fit`. |
| `tile-v` | a number from 0.01 to 1000, in metres | the same as `tile` | How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`. |
| `fit` | nothing, its name is enough | off | Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`. |
| `shift` | 2 numbers, in copies | `0 0` | Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it. |
| `turn` | a number from -360 to 360, in degrees | `0` | Turns the shape around its middle, counter-clockwise seen from above. |
| `pitch` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +x side goes down. |
| `roll` | a number from -360 to 360, in degrees | `0` | Tilts the shape around its middle, so that its +y side goes up. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this shape belongs to, such as a door. It moves with that entity. |
| `shadow` | nothing, its name is enough | blocks light only if it belongs to no entity | Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens. |
| `unseen` | nothing, its name is enough | drawn with its texture | Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges. |

## hull

The smallest shape without dents around 4 to 32 points, such as a rock.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `texture` | the name of a material | required | The material or texture on all sides that have none of their own. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. It replaces `fit`. |
| `tile-v` | a number from 0.01 to 1000, in metres | the same as `tile` | How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`. |
| `fit` | nothing, its name is enough | off | Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`. |
| `shift` | 2 numbers, in copies | `0 0` | Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this shape belongs to, such as a door. It moves with that entity. |
| `shadow` | nothing, its name is enough | blocks light only if it belongs to no entity | Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens. |
| `unseen` | nothing, its name is enough | drawn with its texture | Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges. |
| `at` | 3 words, several times | | A point of the shape. It needs 4 to 32 of them. |
| `on` | 2 words, several times | | The material or texture of a single side: the side, such as `+z`, and a name. |
| `tile-on` | 2 words, several times | | How many metres one copy of the texture covers on a single side: the side and a number. |
| `shift-on` | 3 words, several times | | Moves the texture on a single side: the side and two numbers, as for `shift`. |

## model

A model from a file of the project, such as a barrel.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `model` | the name of a model | required | Its file, without the folder models and the ending: `furniture/chair` is `models/furniture/chair.glb`. |
| `at` | a place: 3 numbers from -1000 to 1000, in metres | required | Where the origin of the model goes. |
| `turn` | a number from -360 to 360, in degrees | `0` | Turns the model around its origin, counter-clockwise seen from above. |
| `pitch` | a number from -360 to 360, in degrees | `0` | Tilts the model around its origin, so that its +x side goes down. |
| `roll` | a number from -360 to 360, in degrees | `0` | Tilts the model around its origin, so that its +y side goes up. |
| `scale` | a number from 0.01 to 100 | `1` | How many times as large it is as in its file. |
| `solid` | one of the choices below | `hull` | What players bump into. |
| `animation` | a text | all that it has, unless two change the same part of it | The animation of its file that it plays again and again, or `none` to stand still. Names with spaces need quotes. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this model belongs to, such as a door. It moves with that entity. |

Choices of `solid`:

- `hull`: They bump into a close convex shape around it.
- `box`: They bump into the box around it, which turns with it.
- `none`: They go through it, and so do shots.

## sprite

A flat picture that always faces the camera, such as a glow or flare.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `sprite` | the name of a material | required | The material or texture to draw. |
| `at` | a place: 3 numbers from -1000 to 1000, in metres | required | Where its middle is. |
| `size` | a number from 0.05 to 100, in metres | `1` | How wide it is, and how tall unless `height` says otherwise. |
| `height` | a number from 0.05 to 100, in metres | the same as `size` | How tall it is, if that differs from `size`. |
| `color` | a color: 3 numbers from 0 to 255 | `255 255 255` | Its red, green and blue tint, from 0 to 255. |
| `alpha` | a number from 0 to 1 | `1` | How solid it is, from 0 to 1. |
| `brightness` | a number from 0 to 100 | `1` | How bright it is. 1 leaves it as it is, and more makes it brighter. |
| `blend` | one of the choices below | `alpha` | How it mixes with what is behind it. |

Choices of `blend`:

- `alpha`: Blends using its alpha.
- `add`: Adds its color to what is behind, for glows.
- `multiply`: Darkens what is behind by its color.

## mark

A fixed flat picture placed on a surface, such as a sign or stain.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `mark` | the name of a material | required | The material or texture to place on the surface. |
| `at` | a place: 3 numbers from -1000 to 1000, in metres | required | A point on or close to the surface. |
| `facing` | 3 numbers from -1 to 1 | required | Direction straight out of the surface. |
| `size` | a number from 0.05 to 100, in metres | `1` | How wide and tall it is. |
| `turn` | a number from -360 to 360, in degrees | `0` | Turns the mark around `facing`, counter-clockwise when looking at it. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this mark belongs to, such as a door. It moves with that entity. |

## ladder

The space in front of the rungs, where players climb. It can't be seen, so build what players see from boxes.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers: west, south and below. Each must be lower than the one of max. |
| `max` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers: east, north and above. |
| `facing` | a direction: a number from -360 to 360, in degrees | required | Where a player looks who climbs it. |

## water

A place full of water, where players swim. Its upper side is the surface.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers: west, south and below. Each must be lower than the one of max. |
| `max` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers: east, north and above. |
| `texture` | the name of a material | required | The material or texture of its surface. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. |
| `liquid` | one of the choices below | `water` | What it is. Scripts can ask for it, and it decides how thick it is. |
| `drag` | a number from 0.5 to 10 | 1 for water, 1.5 for slime and 3 for lava | How thick it is. Twice as much makes swimmers half as fast. |
| `current` | 3 numbers from -5 to 5, in m/s | `0 0 0` | Where it carries players and pieces, and how fast. At most 5 metres a second in all. |
| `switch` | a text | always as strong as it says | The name of the entity that decides how strong it is while the game runs, such as a flow or a fan. |

Choices of `liquid`:

- `water`: Players swim in it easily.
- `slime`: Thicker than water, so players swim more slowly.
- `lava`: Very thick. It hurts nobody by itself, but a script can change that.

## force

A place that changes how players and loose things move in it: wind, a conveyor, a jump pad or another gravity. It can't be seen.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `min` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers: west, south and below. Each must be lower than the one of max. |
| `max` | a place: 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers: east, north and above. |
| `push` | 3 numbers from -100 to 100, in m/s² | `0 0 0` | Wind: where it pushes, and how much speed it gives every second. More than 20.3 upwards lifts players. On the ground, a push of 4 moves them at 1 metre a second. |
| `throw` | 3 numbers from -50 to 50, in m/s | `0 0 0` | A jump pad: where it throws whatever touches it, and how fast. |
| `carry` | 3 numbers from -10 to 10, in m/s | `0 0 0` | A conveyor: where it carries whatever stands on the ground, and how fast. Level, so the third number is 0. |
| `gravity` | a number from 0 to 5 | `1` | How strong gravity is, compared to elsewhere. With half of it, players jump twice as high. |
| `entity` | a text | stays where it is | The name of an entity with shapes that takes it along, such as a wagon or a lift. It turns with that too. |
| `switch` | a text | always as strong as it says | The name of the entity that decides how strong it is while the game runs, such as a flow or a fan. |

## path

A way through the map that something can follow, such as rails. It goes straight from point to point, with a round bend at each one. Nobody sees it.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `path` | a text | required | Its name. No other path of the map can have it. |
| `closed` | nothing, its name is enough | off | Goes on from the last point to the first one. |
| `at` | 3 words, several times | | A point of the path, in the order in which it goes. It needs at least 2, or 3 if it is closed. |
| `radius` | 1 word, several times | | The radius in metres of the bend at the point before it. Without it, the bend is as large as fits. |

## sweep

A rectangle that is drawn along a path, such as a rail, a road or the wall of a tunnel.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `sweep` | the name of a path | required | The name of the path that it follows. |
| `from` | a number from 0 to 10000, in metres | `0` | How many metres after the start of the path it begins. |
| `to` | a number from 0 to 10000, in metres | at the end of the path | How many metres after the start of the path it ends. |
| `min` | 2 numbers, in metres | required | Its lower right corner, as someone sees it who goes along the path: two numbers, how far it is to the left of the path and above it. Negative ones are to the right and below. |
| `max` | 2 numbers, in metres | required | Its upper left corner, to the left of the path and above it. |
| `texture` | the name of a material | required | The material or texture on all sides that have none of their own. |
| `sides` | a whole number from 1 to 128 | as many as it takes to stay within 2 cm of the path | How many flat pieces a quarter of a circle has. |
| `smooth` | nothing, its name is enough | round if each side turns by 45 degrees or less, and flat otherwise | Lets light show it as round. It replaces `sharp`. |
| `sharp` | nothing, its name is enough | round if each side turns by 45 degrees or less, and flat otherwise | Lets light show each side as flat. It replaces `smooth`. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. It replaces `fit`. |
| `tile-v` | a number from 0.01 to 1000, in metres | the same as `tile` | How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`. |
| `fit` | nothing, its name is enough | off | Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`. |
| `shift` | 2 numbers, in copies | `0 0` | Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this shape belongs to, such as a door. It moves with that entity. |
| `shadow` | nothing, its name is enough | blocks light only if it belongs to no entity | Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens. |
| `unseen` | nothing, its name is enough | drawn with its texture | Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges. |
| `on` | 2 words, several times | | The material or texture of a single side: the side, such as `+z`, and a name. |
| `tile-on` | 2 words, several times | | How many metres one copy of the texture covers on a single side: the side and a number. |
| `shift-on` | 3 words, several times | | Moves the texture on a single side: the side and two numbers, as for `shift`. |

## repeat

A box that is there again and again along a path, such as sleepers. Each is turned to the path.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `repeat` | the name of a path | required | The name of the path that it follows. |
| `from` | a number from 0 to 10000, in metres | `0` | How many metres after the start of the path it begins. |
| `to` | a number from 0 to 10000, in metres | at the end of the path | How many metres after the start of the path it ends. |
| `every` | a number from 0.05000000074505806 to 1000, in metres | required | How many metres on the path it is from one to the next. This changes a little, so that they are even from end to end. |
| `min` | 3 numbers from -1000 to 1000, in metres | required | The corner with the lowest numbers, as seen from the path: behind, to the right and below. |
| `max` | 3 numbers from -1000 to 1000, in metres | required | The corner with the highest numbers, as seen from the path: ahead, to the left and above. |
| `texture` | the name of a material | required | The material or texture on all sides that have none of their own. |
| `tile` | a number from 0.01 to 1000, in metres | `2` | How many metres one copy of the texture covers. It replaces `fit`. |
| `tile-v` | a number from 0.01 to 1000, in metres | the same as `tile` | How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`. |
| `fit` | nothing, its name is enough | off | Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`. |
| `shift` | 2 numbers, in copies | `0 0` | Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this shape belongs to, such as a door. It moves with that entity. |
| `shadow` | nothing, its name is enough | blocks light only if it belongs to no entity | Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens. |
| `unseen` | nothing, its name is enough | drawn with its texture | Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges. |
| `on` | 2 words, several times | | The material or texture of a single side: the side, such as `+z`, and a name. |
| `tile-on` | 2 words, several times | | How many metres one copy of the texture covers on a single side: the side and a number. |
| `shift-on` | 3 words, several times | | Moves the texture on a single side: the side and two numbers, as for `shift`. |

## repeat-model

A model that is there again and again along a path, such as lamps. Each is turned to the path.

| Name | Value | Without it | Description |
| --- | --- | --- | --- |
| `repeat-model` | the name of a path | required | The name of the path that it follows. |
| `from` | a number from 0 to 10000, in metres | `0` | How many metres after the start of the path it begins. |
| `to` | a number from 0 to 10000, in metres | at the end of the path | How many metres after the start of the path it ends. |
| `every` | a number from 0.05000000074505806 to 1000, in metres | required | How many metres on the path it is from one to the next. This changes a little, so that they are even from end to end. |
| `model` | the name of a model | required | Its file, without the folder models and the ending: `furniture/chair` is `models/furniture/chair.glb`. |
| `at` | 3 numbers from -1000 to 1000, in metres | `0 0 0` | Where the origin of each goes, as seen from the path: ahead, to the left and above. |
| `turn` | a number from -360 to 360, in degrees | `0` | Turns the model around its origin, counter-clockwise seen from above. |
| `pitch` | a number from -360 to 360, in degrees | `0` | Tilts the model around its origin, so that its +x side goes down. |
| `roll` | a number from -360 to 360, in degrees | `0` | Tilts the model around its origin, so that its +y side goes up. |
| `scale` | a number from 0.01 to 100 | `1` | How many times as large it is as in its file. |
| `solid` | one of the choices below | `hull` | What players bump into. |
| `animation` | a text | all that it has, unless two change the same part of it | The animation of its file that it plays again and again, or `none` to stand still. Names with spaces need quotes. |
| `entity` | a text | part of the world, and never moves | The name of the entity that this model belongs to, such as a door. It moves with that entity. |

Choices of `solid`:

- `hull`: They bump into a close convex shape around it.
- `box`: They bump into the box around it, which turns with it.
- `none`: They go through it, and so do shots.
