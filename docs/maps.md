# Map files

This page explains maps with examples. Two others are complete lists: [all statements](map-statements.md) and [all entity types](entity-types.md).

A map is a text file. This is a complete one:

    isotope-map 1

    ambient 50 50 60
    light at 0 0 2.8  color 255 240 210  brightness 1.5  radius 10
    spawn at -2 0 0  facing 0

    box min -4 -4 -0.5  max 4 4 0  texture tiles     # the floor
    box min 1 -1 0  max 2 0 1  texture crate fit turn 30

Save it in the `maps` folder of a [project](projects.md), then [check and see it](commands.md):

    isotope-editor compile-map --folder my-game --map maps/my.map
    isotope-editor screenshot --folder my-game --map maps/my.map --output my.png

Add `--position '[0, 0, 8]' --pitch -89` to look down from above.

For a larger example, read the [map](../examples/showcase/maps/start.map) of `examples/showcase`. It has materials, a door, a lift, a train and glass that breaks in its hall:

![A hall with a canal, where a train carries crates and a player](screenshots/showcase.png)

To try something out, use its annex, behind the door in the south wall of the reactor. It has an armory with things to hold, a range, a lab and a dark room, so [new features go there](../AGENTS.md#show-what-you-built) instead of into a level of their own. The top of the map has a plan of it:

    isotope-game --project examples/showcase
    isotope-editor --workspace examples run-game --folder showcase --moves '[{ "seconds": 1, "forward": 1 }]'

For a whole game, read the [map](../examples/last-train/maps/start.map) of `examples/last-train`. Its rail yard has what Showcase lacks: stairs, ramps, a ladder, water with currents, a crane, and a train with wagons on a curved path.

![A rail yard at dusk, with a walkway, a bunker and a control room](screenshots/last-train-yard.png)

## Rules

- The first line is `isotope-map 1`. After that, each line is one statement, and their order does not matter.
- `#` starts a comment.
- Distances are in metres. +Z is up, and the floor of a room is usually at height 0.
- Angles are in degrees, counter-clockwise seen from above. 0 points along +X and 90 along +Y.
- Colors are red, green and blue from 0 to 255.
- A mistake stops the map from loading, and the error names the line. [Entities](#entities) are more forgiving.

## Statements

| Statement | Values |
|---|---|
| `ambient R G B` | Light that reaches everywhere, also into every shadow. A little is enough, because light bounces. |
| `light` | A lamp, [described below](#light). `at X Y Z` and `radius` are required. |
| `sky` | Light from above, wherever the map is open. `color` is white and `brightness` is 1 unless given. `top`, `horizon` and `texture` change only [what it looks like](#sky). |
| `sun` | Light from one direction, wherever the map is open to it. `direction X Y Z`, the way the light goes, is required. `color` and `brightness` are as for the sky. |
| `spawn` | `at X Y Z` is where the feet go. A standing player must fit there without being inside a shape, and there must be a floor somewhere below; otherwise the map does not load. `facing` is 0 unless given. A map needs at least one. |
| `box` | `min X Y Z`, `max X Y Z` and `texture NAME` are required. [Single sides](#textures-of-single-sides) can have another texture, or let it lie differently. |
| `wedge` | Like a box, with a slope that `rises` (ramp) or `drops` (arch or vaulted ceiling) to `+x`, `-x`, `+y` or `-y`. |
| `cylinder` | A pillar, pipe or cone, [described below](#curves-and-free-shapes). Its outermost corners reach each side of the box given by `min` and `max`. |
| `arch` | A bent wall, a vault or a ring, [described below](#curves-and-free-shapes). |
| `sphere` | A ball that fills the box given by `min` and `max`, [described below](#curves-and-free-shapes). |
| `hull` | The smallest convex shape around 4 to 32 points, [described below](#curves-and-free-shapes). |
| `model NAME` | A model from a file, such as a barrel, [described below](#models). `at X Y Z` is required. |
| `sprite NAME` | A picture that always faces the player, such as a glow, [described below](#sprites-and-marks). `at X Y Z` is required. |
| `mark NAME` | A picture that lies flat on a surface, such as a sign or a stain, [described below](#sprites-and-marks). `at X Y Z` and `facing X Y Z` are required. |
| `ladder` | A place where players climb, [described below](#ladders). `min X Y Z`, `max X Y Z` and `facing` are required. |
| `water` | A place full of water, [described below](#water). `min X Y Z`, `max X Y Z` and `texture NAME` are required, and `tile SIZE` is as for a box. |
| `force` | Wind, a conveyor, a jump pad or other gravity, [described below](#wind-conveyors-jump-pads-and-gravity). `min X Y Z` and `max X Y Z` are required. |
| `path NAME` | A smooth way through the map, such as for rails, [described below](#paths). |
| `sweep PATH` | A rail, a road or a wall [along a path](#rails-roads-and-tunnels). `min LEFT UP`, `max LEFT UP` and `texture NAME` are required. |
| `repeat PATH` | A box [again and again along a path](#sleepers-and-lamps), such as sleepers. `every`, `min X Y Z`, `max X Y Z` and `texture NAME` are required. |
| `repeat-model PATH` | A model [again and again along a path](#sleepers-and-lamps), such as lamps. `every` and `model NAME` are required. |
| `entity TYPE` | Something that a module of the game brings to life. Any number of properties may follow, each a name and a value. |

These shapes, from `box` to `hull`, also take:

- `turn ANGLE`, `pitch ANGLE`, `roll ANGLE`: turns and tilts the shape around its own middle (around Z, Y and X), in degrees. A positive `turn` goes counter-clockwise seen from above, so its +X side turns towards +Y. A positive `pitch` lowers its +X side and lifts its -X side. A positive `roll` lifts its +Y side and lowers its -Y side. With several of them, `roll` comes first, then `pitch`, then `turn`. Models turn the same way. A `hull` has none of these.
- `tile SIZE`: how many metres one copy of the texture covers. It is 2 unless given. `tile-v SIZE` sets a different vertical size.
- `fit`: stretches the texture over each side exactly once.
- `shift U V`: moves the texture by `U` and `V` copies along each side, for lining up ladders, stripes and panels. The tool **Paint** of the editor [changes these with the mouse](editor.md#build-with-the-mouse).
- `entity NAME`: makes the shape part of the [entity](#shapes-of-entities) with that name.
- `shadow`: lets a shape of an entity [hold light back](#doors-that-hold-light-back), such as a door.
- `unseen`: nobody sees the shape, but players and everything else stop at it as at any other. It is not drawn, gets no light and casts no shadow, and what is behind it is never hidden. It is for the simple shapes inside a [model](#models) with `solid none`, and for a wall that only keeps players in. Its `texture` still says what it is made of, such as for the sound of steps. The editor shows its edges, and so does a `screenshot` with `--show '["collision"]'`. It can't have `shadow`.

Shapes are solid, so a room is made of a floor, a ceiling and four walls. Players walk through nothing that you can see, except [water](#water).

### Textures of single sides

    box min 0 0 0  max 4 0.3 3  texture bricks  on +y plaster  on +z concrete    # plastered inside
    wedge min 4 0 0  max 6 2 1  rises +x  texture concrete  on slope tiles
    box min 7 0 0  max 9 2 2  texture metal  fit  tile-on +z 0.5  shift-on -x 0.25 0

`on SIDE NAME` gives one side of a `box`, `wedge` or `hull` another texture. Write it once for each such side. Two more values change how the texture lies on one side, whether it has one of its own or not:

- `tile-on SIDE SIZE`: the size of the texture there, in metres, instead of the `tile`, `tile-v` or `fit` of the shape.
- `shift-on SIDE U V`: how far it is moved there, in copies, instead of the `shift` of the shape.

The tool **Paint** of the editor [writes them](editor.md#line-up-a-texture). All of them can be anywhere in the line. If one comes twice for the same side, the last one counts.

- The sides are `+x`, `-x`, `+y`, `-y`, `+z` (above) and `-z` (below), and `slope` for the slope of a `wedge`. They turn with the shape: with `turn 90`, the side `+x` looks along +Y.
- A `wedge` has no upper side if it `rises`, no lower one if it `drops`, and none at its thin end. Naming a side that isn't there is a mistake.
- The sides of a `hull` are called by where they look: `+x`, `-x`, `+y`, `-y`, `+z` or `-z`, or any other direction as three numbers with commas and no spaces, [such as `0.7,0,0.7`](#curves-and-free-shapes).
- `tile`, `tile-v`, `fit` and `shift` count for all sides that have no `tile-on` or `shift-on`.
- Each side has the sound of steps and the light of its own material, so a box can shine on one side only.
- One side that is see-through makes the whole shape let light through and hide nothing, so a pane can have a frame of metal around its edges. Give the side across from it a see-through texture too, or light comes through what looks like a wall.
- A `breakable` breaks into what covers most of the shape.

## Curves and free shapes

    box min -8 -5 -0.2  max 8 9 0  texture tiles
    arch min -4 5 -1.5  max 4 9 1.5  texture bricks  along x  from 0 to 180  thickness 0.3  sides 16   # a vault
    arch min 2 -4 0  max 7 1 2.5  texture bricks  from -90 to 90  thickness 0.3      # a bent wall
    cylinder min -6 -3 0  max -5 -2 3  texture concrete  sides 24  top 0.7           # a pillar
    cylinder min -6 1 0.5  max -3 1.5 1  texture metal  along x  sides 16            # a pipe
    sphere min -1 -3 0  max 0.5 -1.5 1.5  texture metal  sides 20
    hull at -3 -4 0  at -1.5 -4 0  at -2 -3 0  at -3.2 -3 0  at -2.5 -3.6 0.9  texture concrete   # a rock
    hull at 3 -4 0  at 5 -4 0  at 3 -3 0  at 5 -3 0  at 3 -4 1  at 3 -3 1  texture concrete  on 1,0,2 tiles   # a ramp

| Value | For | Meaning |
|---|---|---|
| `at X Y Z` | `hull` | A corner. Write it 4 to 32 times. Points inside the shape change nothing, and points in one plane give one face. A shape can have 32 faces. |
| `sides N` | `cylinder`, `arch`, `sphere` | How many flat sides go around it, or along the part of the `arch` that is there. 3 to 30, and 12 unless given. |
| `along x`, `y` or `z` | `cylinder`, `arch` | The way it is long. `z` unless given, so it stands. |
| `top SCALE` | `cylinder` | How wide the end with the higher coordinate is. 1 unless given, and 0 is a tip. |
| `from ANGLE to ANGLE` | `arch` | The part of the ring that is there. If it lies, 90 is up, and 0 is towards +Y (`along x`) or +X (`along y`). |
| `thickness SIZE` | `arch` | From the inside to the outside |
| `smooth`, `sharp` | `wedge`, `cylinder`, `arch`, `sphere` | Whether light shows it as round, or each side as flat. Round unless given, if each side turns by 45 degrees or less. A `wedge` is flat unless it is `smooth`: then it looks like a quarter of a pipe, for rounding an edge. |
| `wrap N` | `cylinder`, `arch`, `sphere` | How many copies of the texture fit around the curve. |

- The box of an `arch` is the one around the whole ring, also if only a part of it is there. So a vault over walls 3 metres high has its `min` below 3 and its middle at 3.
- If the box is not square, the curve is part of an ellipse, and its angles are stretched with it.
- An `arch` is as many shapes as it has sides, and a `sphere` about half as many. [Limits](#limits) count them all. Their parts meet exactly.
- Textures go on around a curve without a seam. Around a whole one, `tile` changes a little so that whole copies fit. On a cone or ball, the texture agrees only halfway up each side.
- On a vault, rows of bricks run along it, as on the walls below.
- `fit` puts one copy on each flat side.
- [Single sides](#textures-of-single-sides) of a `hull` can have another texture. `on 1,0,2 tiles` means the side that looks one metre along +X for every two metres up. The numbers can be rounded, because the side that looks most that way counts. If none is within 2 degrees, it is a mistake, and the error lists the sides that are there. Write the same word for a side each time, also after `tile-on` and `shift-on`.

## Models

    model barrel at 2 1 0  turn 30
    model furniture/chair at 3 1 0  scale 1.2  solid box
    model poster at 0 3.9 1.5  solid none
    model fan at 0 0 2.8  animation "Fan Action"

`model NAME` shows the file `models/NAME.glb` of the [project](projects.md). The name has no folder `models` and no ending, so `furniture/chair` is `models/furniture/chair.glb`. [From Blender](models.md#from-blender) says how to make one.

| Value | Unless given | Meaning |
|---|---|---|
| `at X Y Z` | required | Where its origin goes: the point where all axes are 0 in Blender |
| `turn`, `pitch`, `roll` | 0 | Turn and tilt it around its origin (around Z, Y and X), in degrees. Without them, it looks along -Y, as its front does in Blender. |
| `scale` | 1 | How much larger it is than in Blender, from 0.01 to 100 |
| `solid` | `hull` | What players bump into, described below |
| `animation NAME` | all, if they fit together | What it plays again and again, described below. `animation none` lets it stand still. |
| `entity NAME` | none | Makes it part of the [entity](#shapes-of-entities) with that name |

- **Size:** `isotope-editor list-assets --folder my-game --kind model` lists all models with their size. `min` and `max` are the corners of the box around each, seen from its origin. If `min` has 0 as its last number, the model stands on the floor with `at X Y 0`.
- **What players bump into:** `solid hull` is a close convex shape around the whole model, and `solid box` is the box around it, which turns with it. Both fill what is hollow, such as the space below a table or inside of an arch. With `solid none`, players and shots go through it.
- **Something hollow**, such as a shelf or a gate: write `solid none`, and put a few simple shapes where players should bump into it. Add `unseen` to each of them, so that only the model is drawn, and they can be as large as the model or larger:

      model gate at 6 0 0  solid none
      box min 5.9 -1.5 0  max 6.1 -1.2 2.5  texture metal  unseen
      box min 5.9 1.2 0   max 6.1 1.5 2.5   texture metal  unseen

  The same works for a model of an [entity](#shapes-of-entities), such as a wagon: give the boxes `entity NAME` too, and they move with it.
- **Light:** the whole model gets the light of the place where it is, as players do. So no shadow ends in the middle of it, and a very large model looks flat. Build walls and floors from shapes.
- **Shadow:** it casts one. The parts that are see-through don't, and a model of an entity doesn't either. All different models of a map may have 1,000,000 triangles together. Those that are too many cast no shadow.
- **Lamps:** a `light` inside of a closed model, such as a lantern, stays in there. Put it just outside, or make the glass of the lantern see-through.
- **Hidden rooms:** a model [hides nothing](#hidden-rooms-and-leaks) that is behind it, and closes no hole in a wall.
- **Animations:** a model plays those of its file again and again, each with its own length. If two of them change the same thing, such as `walk` and `run` of a character, it stands still until `animation NAME` chooses one. A name with spaces needs quotes, as in `animation "Fan Action"`. All models with the same file and animation move alike. One that nobody can see costs no time. `isotope-editor compile-map` warns about a name that the file doesn't have, and lists those that it has. Such a model stands still.
- **What doesn't move with an animation:** what players bump into, the shadow and the place where the light comes from stay as at rest. A model of an [entity](#shapes-of-entities) plays too, wherever the entity moves it.
- **Changes while you play:** a new version of the file shows within about a second. What players bump into and the shadow stay as they were until the map is opened again. Until then, someone who joins needs the old file, unless the new one stops players in the same places.
- **Far away**, a model is drawn with [fewer triangles](models.md#from-far-away), which nobody should notice.
- **A missing or broken file** doesn't stop the map from loading. The model shows nothing and stops nobody, and `compile-map` lists it with its line. Only a player start that stands on a model needs it.
- **Limits:** a map can place 2,048 models, from 256 different files. Their textures count with [those of the map](#limits), also those of versions that an artist made for far away. `compile-map` warns if all placed models have more than 2,000,000 triangles together, each place counted in full detail, and names the model that adds the most. Place fewer, or make a lighter one with [`reduce-model`](models.md#heavy-models).

## Sprites and marks

    sprite glow at 2 0 2.6  size 1.2  color 255 190 110  blend add    # around a lamp
    mark danger at 0 4 1.6  facing 0 -1 0  size 0.6                   # a sign on the north wall

Both show a [material](materials.md) or a picture of `textures`. `glow` and `danger` are the project's own; the engine has none. Nobody bumps into them, and they don't change the light of the map.

![A glow around a lamp, a sign on the wall and a burnt place on the floor](screenshots/sprites-and-marks.png)

**A sprite** always faces whoever looks at it, and nothing lights it:

- `size` is how wide it is in metres, and `height` how tall, if that differs.
- `blend` says how it mixes with what is behind it. `alpha` covers that as far as the picture is not see-through. `add` makes it brighter, for glows and flares, and `multiply` darker, for haze and smoke.
- `color` tints it, `alpha` makes it fainter and `brightness` makes it stronger.
- It is drawn in the right order with glass, water and other sprites, by the distance to its middle. What stands in front of it covers it.

**A mark** sticks to a wall, a floor, a ceiling or a slope, gets the light of the place, and ends where the surface ends:

- `at` is a point on the surface, and `facing` points straight out of it: `0 0 1` on a floor, `0 -1 0` on a wall that is seen from the south.
- `turn` turns it on the surface, counter-clockwise, in degrees.
- `entity NAME` puts it on a door, a lift or a train, with which it moves. Without that, it only sticks to shapes that stay in their place.
- Where several overlap, the later line covers the earlier one. Models get none.

Scripts can use both while the game plays. [`place_mark`](script-functions.md#place_mark) on the server leaves one where something hit, for [holes and burns](scripts.md#marks-on-surfaces). [`draw_sprite`](view-functions.md#draw_sprite) in a view script shows a sprite to one player, such as an arrow above a goal.

## Sky

Players see the sky wherever nothing else is. By itself it has the `color` of its light: paler at the horizon, stronger above. The [sun](#statements) is a disc in its place. All of these are optional:

    sky color 155 182 225  brightness 1.5  top 110 156 214  horizon 236 219 194  texture desert-sky

| Value | Meaning |
|---|---|
| `top R G B` | The color straight above |
| `horizon R G B` | The color at the horizon. A darker shade of it is seen below, where the map has no ground. |
| `texture NAME` | A picture that goes around the horizon, such as mountains and clouds |

The picture is 360 degrees wide, so its left and right edges must fit together. Its lower edge is the horizon, and its middle is where `facing` is 0, which is +X. It runs as someone sees it who looks there: what is left in the picture is on their left, so a quarter of the width left of the middle is +Y, a quarter right of it is -Y, and both edges meet at -X. One that is four times as wide as high reaches up to the top. Where it is transparent, the colors and the sun show through, and its upper quarter fades out by itself. `examples/crossfire/tools/make_sky.py` makes one.

## Light

The light of a map is calculated once, with soft shadows and with the light that surfaces pass on to each other. A red wall makes the floor beside it a little red.

    ambient 20 21 27
    sky color 140 175 225  brightness 3
    sun direction -0.45 1 -0.95  color 255 228 185  brightness 4
    light at 0 0 3  color 255 200 130  brightness 5  radius 12  toward 2 0 0  cone 45
    box min -1 -1 3.9  max 1 1 4  texture lamp fit

| Value of a `light` | Unless given | Meaning |
|---|---|---|
| `at X Y Z` | required | Where it is. It must not be inside a shape. |
| `radius` | required | Where its light ends, in metres |
| `color R G B` | white | Its color, as something white shows it |
| `brightness` | 1 | 1 shows a texture as it is, right next to the light. Half of that is left at a fifth of the radius, and a tenth at a little more than half of it. Rooms often need 2 to 10. |
| `size` | 0.1 | Radius of the shining ball. A larger one has softer shadows. |
| `toward X Y Z` | in all directions | Makes it a spotlight that points to this place |
| `cone` | 60 | Angle of a spotlight in degrees, from edge to edge |
| `entity NAME` | always on | The entity that switches it, usually a [`lamp`](#lamps) |

- **Shining surfaces:** the texture `lamp` lights up its surroundings, and so does any [material](materials.md) with `light`. This looks best for lamps that players can see.
- **Sky and sun** come in through windows and missing ceilings. A closed map gets none.
- **Glass** colors the light that goes through it, and a fence weakens it.
- **What moves**, such as a door, casts no shadow, unless [the map asks for it](#doors-that-hold-light-back). It lights up nothing, unless it belongs to a lamp that a light names.
- `ambient 255 255 255` shows a map without any shadows.

Points where light is calculated are 12.5 cm apart. In a map that is a lot of work they are further apart, and shadows get coarser: those of lamps first, and those of the sun last. `compile-map` says how long it took. `--quality preview` is about ten times faster and coarse, for trying things out.

## Ladders

    box min 2 -2 0  max 6 2 3  texture bricks                 # the ledge
    ladder min 1.7 -0.4 0  max 1.95 0.4 3  facing 0
    box min 1.95 -0.4 0  max 2 0.4 3  texture metal           # what players see of it

A `ladder` is the space in front of the rungs, where a player holds on. It is no shape and can't be seen, so build the rails and rungs from boxes. `facing` is the way a player looks who climbs it, as for a spawn.

![A player on a ladder in Crossfire](screenshots/ladder.png)

- Moving towards the ladder leads up and moving away from it leads down. Looking up or down does the same, so whoever looks down steeply climbs down. Without a key pressed, players stay where they are.
- Jumping pushes players off. They also leave at the sides, and by walking away from it on the ground.
- Let it end exactly as high as the ledge, so that players walk onto it. If it ends below, they can't get past the edge.
- It needs something solid behind it, or players climb through. Rungs with gaps are enough if players don't fit between them.
- A ladder can go on where another ends. Where several touch a player, the one that ends highest counts.
- Leave 1.5 metres or more between the wall behind it and the one opposite. Someone who jumps off in a narrower shaft may fall to its end, because players only hold on again after they have left the ladder.
- 0.2 to 0.3 metres is a good depth. Less is easy to miss from above, and more catches players who only pass by.
- A ladder never moves, also not with an entity.

## Water

    box min -4 -4 -2.2  max 4 4 -2  texture tiles                   # the bottom
    water min -4 -4 -2  max 4 4 -0.3  texture water

`water` fills a box, whose upper side is the surface. `texture water` is the engine's own, which needs no file: plain and see-through, so that the bottom shows. A project replaces it with a [material](materials.md) called `water`, or uses another name. A picture `textures/water.png` of the project without such a material is shown as it is, like any other, so it is not see-through. It is no shape: players and things fall through it, and it shows only its surface, from above and from below. The walls and the bottom around it are boxes.

| | |
|---|---|
| ![Water from above, with a lamp below its surface](screenshots/water-above.png) | ![Water from below, in blue fog](screenshots/water-below.png) |

- **Players swim** where they look as soon as more than half of their body is in it, and wade more slowly the deeper it is before that. Space brings them up, and without any key they sink. At the surface they climb onto an edge that is at most 60 cm above it by swimming against it. A higher one needs a ramp, stairs or a [ladder](#ladders). A tunnel full of water should be at least 2 metres high.
- **Pieces of wood** that broke float, and others sink.
- `liquid` is `water`, `slime` or `lava`. It decides how thick it is, and scripts can ask for it with [`player_water`](script-functions.md#player_water), which also tells how deep a player is. It hurts nobody by itself.
- `drag` changes how thick it is, from 0.5 to 10: twice as much makes swimmers half as fast. It is 1 for water, 1.5 for slime and 3 for lava unless given.
- `current` carries players and pieces along, such as `current 1.5 0 0` for 1.5 metres a second to the east. At most 5.
- **The surface** is as see-through as the alpha channel of its texture says, also if its [material](materials.md) is not `"blended"`. It makes gentle waves by itself, and a `scroll` lets it flow. `glow` helps in dark places.
- **Under water**, everything has the average color of the texture, as bright as the light on the surface (or in the water, if it is full up to the ceiling), and disappears in it after 16 metres.
- **Light** that goes through gets the color of the texture, as with glass. Each `water` counts once, however deep it is.
- **Other shapes** may stand in the water and reach through its surface, also glass. A door or another moving shape of glass should stay on one side of it, or parts of it are drawn in the wrong order. The same goes for what is left after surfaces have cut the glass of a map 20,000 times.
- Several can touch, for a pool that is no rectangle. Where one ends inside or right below another, the water goes on without a surface. Better don't let them overlap, because light that goes through two gets their color twice.
- `switch NAME` lets an entity [stop, slow down or turn around the current](#switch-wind-conveyors-and-currents).
- It must be at least 1 cm in each direction, never moves and can't belong to an entity.

A game asks `map_api::under_water` whether a point is under water, and how deep. The server and the clients get the same answer.

## Wind, conveyors, jump pads and gravity

    force min 0 0 0  max 2 8 0.3   carry 0 1.5 0       # a conveyor
    force min 4 0 0  max 5 1 0.2   throw 0 3 12        # a jump pad
    force min 7 0 0  max 9 2 5     push 0 0 28         # a fan in the floor
    force min 0 9 0  max 20 30 20  gravity 0.3         # on the moon

A `force` is a place that moves whatever is in it. It is no shape and can't be seen, so build the belt, the pad or the fan from boxes. One of them can do several things at once.

| | Meaning |
|---|---|
| `carry` | How fast it carries whatever stands on the ground, in metres a second. It is level, so the third number is 0. At most 10. |
| `throw` | How fast whatever touches it flies off, in metres a second. At most 50. |
| `push` | How much speed it gives every second, like wind. At most 100. |
| `gravity` | How strong gravity is, compared to elsewhere, from 0 to 5 |

- **Players, and [things to push](#things-to-push-and-carry)**, move in it, and the pieces of what broke. What [flies as a projectile](weapons.md) doesn't notice it, and neither do doors, lifts and trains. Who is on a ladder notices only `throw`, which takes them off it.
- **A conveyor** begins right above its belt and needs only 10 to 50 cm of height. Walking on it is faster one way and slower the other. Let its texture `scroll` to show where it goes.
- **A jump pad** throws to the same height every time, however fast players fall onto it. To throw them `h` metres high, use the square root of 40.6 x `h` as the third number: 9 for 2 metres, and 12.7 for 4. On an axis with 0, they keep their own speed. So a pad that throws only upwards lets runners fly on, and one without a third number makes them faster.
- **Wind** of more than 20.3 upwards is stronger than gravity and lifts players, who go up and down at its upper end. On the ground, friction holds against it: a push of 4 moves players there at 1 metre a second.
- **With half the gravity**, players jump twice as high, and with 0 they fly on until something stops them. So give them a way out.
- Who swims, and a crate in water, notices only `throw`, because water has a [`current`](#water) of its own.
- Where several overlap, `push` and `carry` add up, `gravity` is multiplied, and the last `throw` in the map counts. Together they are never stronger than one can be.

Each player's computer calculates all this too, so that a slow connection doesn't delay it.

### Switch wind, conveyors and currents

    entity rotor   name fan    settle 2
    entity flow    name belt   on false  settle 1
    entity flow    name river  strength 0.5
    entity button  name stop   target "fan belt"
    box min 0 0 0      max 2 2 0.1      texture metal   entity fan
    box min 4 1 1      max 4.1 1.2 1.2  texture metal   entity stop
    force min 0 0 0.1  max 2 2 5        push 0 0 28     switch fan
    force min 5 0 0    max 7 8 0.3      carry 0 1.5 0   switch belt
    water min 9 0 -2   max 12 8 -0.3    texture water   current 0 2 0  switch river

With `switch`, an entity decides how strong a `force` or the `current` of a `water` is while the game runs. One entity can switch several. Buttons, levers, triggers and scripts activate it as they do a door.

- **`flow`** is made for this and needs no shapes. Activating it turns what it switches on or off. `strength` is how strong that is when it is on, compared with the map: 0.5 is half, and -1 goes the other way.
- **A [`rotor`](#things-that-turn)** blows only while it turns, so a fan needs nothing else. It stands still for a moment when someone is in its way, and its wind goes on.
- `settle` is how many seconds the change takes, such as for a fan that slowly speeds up: 0 for a flow and 1 for a rotor unless given.
- **Any other entity**, also of a type from a script, leaves it as strong as the map says until a script calls [`set_strength`](script-functions.md#set_strength). Once the entity is removed, it stops.
- With half the strength, `push`, `throw`, `carry` and `current` are half as fast, and `gravity` is halfway between its value and 1. The strength is never more than 1, so write the strongest wind into the map.
- A change begins a quarter of a second after its cause, so that all players know of it in time. Only one that turns a slow change around, such as a fan that is switched on again while it slows down, begins at once.
- Water stays where it is, and as thick. What `scroll`s, such as the texture of a belt, goes on scrolling.

### Forces that move

    path rail  at 0 0 1  at 20 0 1
    entity train  name cart  path rail
    box min -2 -1 0      max 2 1 0.2    texture planks  entity cart
    force min -2 -1 0.2  max 2 1 0.6    carry 1 0 0     entity cart

With `entity`, a `force` belongs to a door, lift, train or anything else that has shapes, and moves and turns with it: a conveyor on a wagon, or wind in front of a fan on a crane. Its directions turn too, and `carry` comes on top of the speed of the train. Once the entity is removed, its forces are gone as well. It can have a `switch` too.

## Paths

    path rails  at 0 0 0  at 20 0 0 radius 8  at 20 16 0 radius 8  at 40 16 2
    path loop   at 0 0 0  at 10 0 0  at 10 10 0  at 0 10 0  closed

A `path` is a way through the map. It goes straight from each `at X Y Z` to the next, and every corner is rounded with a part of a circle. Nobody sees it, but [rails, roads, tunnels](#rails-roads-and-tunnels), [sleepers and lamps](#sleepers-and-lamps) and [trains](#trains-on-paths) follow it, and change when it does. [Scripts](script-functions.md#follow_path) can let any entity with shapes follow it.

- Each path has a name of its own, with up to 64 letters, digits, `-` and `_`. An entity may have the same name.
- It cuts the corners, so it doesn't touch the points in the middle, only those without a corner. Points can be at any height, and the bends then go up or down too.
- `radius`, after a point, is the radius of the bend there, from 0.01 to 1,000 metres. Without it, the bend is as large as fits if it takes up to half of the way to each of the two points beside it.
- A bend with a `radius` can take more than half, as long as the bends beside it leave room. A right angle takes as many metres of the way on both sides as its radius. So the points in the middle of `rails` must be at least 16 metres apart. If a bend doesn't fit, the error says which radius would.
- `closed` leads from the last point back to the first, which also becomes a bend. Such a path needs at least 3 points, and others 2. Don't repeat the first point.
- Points next to each other must be at least 1 cm apart. A path can't turn by more than 175 degrees at a point: use two points beside each other to turn around.

### Rails, roads and tunnels

    path rails  at 0 0 0  at 20 0 0 radius 8  at 20 20 3 radius 8  at 45 20 0
    sweep rails   min -0.8 0  max -0.7 0.15  texture metal
    sweep rails   min 0.7 0  max 0.8 0.15  texture metal
    repeat rails  every 0.6  min -0.1 -1.1 -0.1  max 0.1 1.1 0  texture planks

These four lines are a whole track, with two rails and sleepers. `sweep PATH` draws a rectangle along a path. Look along the path to see its corners: the first number is how far to the left of the path, and the second how far above it. Negative ones are to the right and below. So a road is `min -2 -0.2  max 2 0`, and a tunnel is a floor, two walls and a ceiling.

| Value | Unless given | Meaning |
|---|---|---|
| `min LEFT UP`, `max LEFT UP` | required | The lower right and the upper left corner |
| `from METRES`, `to METRES` | the whole path | The part of the path that has it, in metres from its start |
| `sides N` | as many as stay within 2 cm of the path, and at least 4 | How many flat pieces a quarter of a circle has, from 1 to 128 |
| `smooth`, `sharp` | round if no piece turns by more than 45 degrees | Whether light shows bends as round, or each piece as flat |

It also takes `texture`, `tile`, `tile-v`, `fit`, `shift` and `entity` as other shapes do, and [single sides](#textures-of-single-sides): `+y` is the left one, `-y` the right one, `+z` is above, `-z` below, `-x` at its start and `+x` at its end.

- **The path can come later in the file**, and several lines can follow the same one.
- **It is always upright:** it climbs with the path, but never leans to a side.
- **Pieces:** a straight part is one shape. A bend has as many as `sides` says for its angle, or twice as many if it also climbs. Neighbours meet exactly, without a gap. [Limits](#limits) count them all, and `compile-map` lists under `many` how many a line makes.
- **Side by side:** what follows the same path is cut at the same places, so a road and its kerb have no gap between them, also where one ends. Give them the same `sides`, or none.
- **Textures** go on along the path, with their right side where the path leads. Seen from above, the left side of the path is up. On a path that is `closed`, `tile` changes a little so that whole copies fit.
- **Tight bends:** the radius must be larger than what reaches to the inside of the bend. The error names the point of the path and a radius that is enough.
- **Steep parts:** nothing can follow where the path is steeper than 80 degrees. Players walk up to about 45.

### Sleepers and lamps

    path rails          at 0 0 0  at 40 0 0
    repeat rails        every 5   min -0.1 2 0  max 0.1 2.2 3  texture concrete  from 10  to 30
    repeat-model rails  every 12  model lamp  at 0 2 0  turn 90

`repeat PATH` is a box, and `repeat-model PATH` a [model](#models), every so many metres. Each is turned to where the path leads and tilted where it climbs. Places are seen from the path: the first number is ahead, the second to the left and the third above.

- `every` changes a little, so that they are even from the first, at the start of the path, to the last, at its end. Around a path that is `closed`, there is no odd gap. `from` and `to` are as for a `sweep`.
- A box takes `tile`, `tile-v`, `fit`, `shift`, `entity` and [single sides](#textures-of-single-sides) as others do. Each has the same piece of the texture.
- A model takes `at`, which is where its origin goes, and `turn`, `pitch`, `roll`, `scale`, `solid` and `entity`, as other models do. Its `turn` is added to that of the path, and 0 lets its +x side look ahead.

In the editor, things along a path have no place of their own. They move and turn together with the path, and can't be cut or scaled. Copies and [groups](#groups) bring their path along.

### Your own sets for paths

The tool [**Path**](editor.md#draw-a-path) and [`change-things`](commands.md#change-a-path) lay rails, a road or a tunnel along a path. Every [group](#groups) of a project that has one path, and otherwise only what follows it, is such a set too:

    isotope-group 1
    path line  at 0 0 0  at 12 0 0
    sweep line  min -0.05 1  max 0.05 1.1  texture metal
    repeat line  every 2  min -0.05 -0.05 0  max 0.05 0.05 1  texture metal

Saved as `groups/fence.group`, this is a fence. Its own path doesn't matter: the lines follow the chosen one instead. This command makes a path and puts the fence there:

    isotope-editor change-things --folder my-game --map maps/start.map --steps '[
        { "add": ["path yard  at 0 0 0  at 20 0 0  at 20 20 0"] },
        { "paths": ["yard"], "lay": { "set": "groups/fence.group" } }
    ]'

## Hidden rooms and leaks

The game draws only the parts of a map that can be seen from where the player is. It finds them by itself: it splits the map into areas along its walls, and there is nothing to mark. `compile-map` says how many `areas` there are, and `screenshot` how many of them are visible from its camera.

- Walls that reach from the floor to the ceiling, with doorways and windows in them, split a map well. Several shapes in one line work like a single wall.
- Doorways that are not in line hide more.
- Walls at an angle work too. Curved ones made of many shapes are not split along.
- Shapes with a transparent material hide nothing. But one that closes a yard at the top, as a sky, keeps players from ever being above it, so that other rooms stay hidden.

Surfaces that nobody can ever see, such as the outer side of a tunnel, are left out of the game. The editor still shows them. A roof stays if players can see it from a yard. A camera that a script puts outside of all rooms sees them only if its place is in a property of an entity, such as `camera "15 5 5"`, and not above or beside the whole map.

A map can have holes to the outside. `compile-map` warns about one and says where it is, such as `the map is open to the outside at 13.3 3.3 1.3`.

Close the hole with a shape. The game works without that, but a player can fall out, and rooms may see each other through the outside, which costs speed. Ignore the warning if the map is open on purpose, such as a yard without a ceiling. Holes narrower than 0.25 metres may be missed, and wider ones in maps of more than 60,000 cubic metres.

### Faces that flicker

Where two shapes have a face in the same plane, facing the same way, both are drawn. If they show different pictures there, they flicker when the player moves. `compile-map` warns about it, with the lines of both shapes: `the shapes on lines 258 and 259 flicker at 15.55 -5 -0.25`. Cut one of them back so that they only touch, or move it by 1 cm. The same texture that goes on without a shift is fine, as is what other shapes cover or nobody can see. Shapes that move are not checked.

The 20 largest places are listed, and then how many more there are.

## Entities

```text
entity relay  name both  target "hall cargo"  delay 1.5
entity sign  text "Up, \"slowly\""
```

Which types exist, and which properties they have, depends on the modules of the game. The engine brings those [below](#doors-lifts-trains-buttons-and-triggers). There is no `sign`, so that line is only an example.

- A value with spaces goes in quotes. In quotes, write `\"` for a quote and `\\` for a backslash; `#` does not start a comment.
- Numbers are written `1.5`, positions `"1 2 3"`, and yes or no `true` or `false`.
- Every entity can have a `name`. Others refer to it by that name, from any line. Several can share one.
- A property that is left out keeps the default of its type.
- An unknown type, an unknown property, a value of the wrong kind or a name that nothing has does not stop the map from loading, because another game may know it. The server skips that part and logs a warning with the line, and `compile-map` lists it.
- Anything else that is wrong, such as a missing value or the same property twice, is a mistake like any other.

### Shapes of entities

    entity lift  name cargo  move "0 0 4"
    box min 0 0 0  max 2 2 0.2  texture metal  entity cargo
    box min 0 0 0.2  max 0.1 2 1.2  texture metal  entity cargo
    model barrel at 1 1 0.2  entity cargo

- [Models](#models) can name an entity too, and belong to it as shapes do.
- All shapes that name an entity move together with it. The map puts them where they start.
- An entity with shapes needs a name that no other entity has. A shape that names no entity, or one of several, is a mistake that stops the map from loading.
- They stay solid and visible when the game does not know the type of the entity, but nothing moves them.
- They are lit by the light of the place where they are, as players are, and cast no shadow unless [the map asks for it](#doors-that-hold-light-back). Where the map puts them, they have finer shades.

### Doors, lifts, trains, buttons and triggers

    entity door    name hall   move "0 0 2.3"  wait 5
    entity lift    name cargo  move "0 0 4"
    entity button  name start  target "hall cargo"  delay 0.5  use true
    box min 0 0 0    max 1.6 0.2 2.4  texture metal  entity hall
    box min 5 0 0    max 7 2 0.2      texture metal  entity cargo
    box min 2 -0.1 1  max 2.3 0 1.3   texture crate  entity start

A player who walks into this button, or [looks at it and presses the use key](#the-use-key), opens the door and calls the lift. The engine's own map `machines` has all three and a trigger.

| Type | What it does | Needs shapes | Can be activated |
|---|---|---|---|
| `door` | Moves away when it is activated, waits, and returns | yes | yes |
| `lift` | The same, but starts a quarter of a second later, so that everyone sees it start smoothly | yes | yes |
| `train` | Goes from one `stop` to the next, or [along a path](#trains-on-paths). Activating it starts it, or makes it stay at the next stop. | yes | yes |
| `follower` | [A wagon](#trains-of-several-wagons) that follows a train on its path | yes | no |
| `stop` | A place for trains | no | no |
| `breakable` | [Breaks into pieces](#things-that-break) when it is activated, or something [strikes](script-functions.md#strike) it | yes | yes |
| `pushable` | [A thing to push, pull, carry and throw](#things-to-push-and-carry) | yes | no |
| `button` | Activates its targets when a player touches it or [uses it](#the-use-key) | yes | no |
| `trigger` | Activates its targets when a player enters an area that nobody is in | no | no |
| `relay` | Activates its targets when it is activated, for a chain of things with different delays | no | yes |
| `lamp` | [Turns lights on and off](#lamps) | no | yes |
| `teleporter` | [Puts players who enter an area somewhere else](#teleporters) | no | yes |

Properties of `door` and `lift`:

| Property | Default | Meaning |
|---|---|---|
| `move` | `"0 0 2.5"` for a door, `"0 0 3"` for a lift | How far it goes, and which way |
| `speed` | 2 | Metres per second, up to 36 |
| `wait` | 3 | Seconds until it returns. If negative, it stays until it is activated again. |
| `starts_away` | `false` | Whether it is at the other place at first. It then goes to where the map puts it when it is activated, and returns to the other place. So a door that is open at first still gets the light of a closed one, and can [hold light back](#doors-that-hold-light-back). |
| `touch` | `false` | Whether players also start it by touching it or stepping on it |
| `use` | `false` | Whether players also start it with [the use key](#the-use-key) |

Properties of `button`, `trigger` and `relay`:

| Property | Default | Meaning |
|---|---|---|
| `target` | none | Names of what it activates, with spaces between them, so such a name can't contain any. Every entity with one of the names is meant, up to 64. |
| `delay` | 0 | Seconds until it does |
| `wait` | 1, or 0 for a relay | Seconds until it works again. If negative, it works only once. |
| `touch` | `true` | Whether players start it by touching it, only for a `button` |
| `use` | `false` | Whether players start it with [the use key](#the-use-key), only for a `button` |
| `min`, `max` | none | Two corners of the area, only for a `trigger` |
| `holds` | `false` | Whether doors, lifts and levers among its targets [stay open](#doors-that-stay-open) as long as somebody is in the area, only for a `trigger` |
| `left` | none | Names of what it activates when nobody is in the area any more, only for a `trigger` |

Properties of `train`, `stop` and `breakable`:

| Property | Default | Meaning |
|---|---|---|
| `first` of a train | none | Name of the stop it goes to first |
| `speed` of a train | 3 | Metres per second, up to 36 |
| `runs` of a train | `false` | Whether it starts by itself |
| `move` of a stop | `"0 0 0"` | How far the stop is from where the map puts the train |
| `next` of a stop | none | Name of the stop after this one. Without one, the train stays until it is activated, and then goes to its first stop. |
| `wait` of a stop | 0 | Seconds that the train stays, at least a quarter of a second. If negative, it stays until it is activated. |
| `target` of a stop | none | Names of what the train activates when it arrives |
| `target` of a breakable | none | Names of what it activates when it breaks |
| `touch` of a breakable | `false` | Whether players break it by touching it or stepping on it |
| `struck` of a breakable | `true` | Whether a blow breaks it, which [scripts](script-functions.md#strike) give |
| `pieces` of a breakable | as its materials say | `wood`, `glass`, `metal` or `stone`: what it breaks into, and how that sounds |

- Activating a door again while it is open makes it wait longer. While it closes, it opens again. While it opens, this changes nothing.
- Whoever jumps or walks off a lift or train keeps its speed. A jump on a train that goes straight on ends where it began, and a lift that goes up throws a jump higher.
- Players on a lift come along, also on the head of someone else, and players in the way are pushed. If someone has no room, the door or lift turns around, and a train waits a moment.
- A train turns only [on a path](#trains-on-paths). All of these pass through walls and through each other, so a door can disappear into the wall.
- `compile-map` lists targets that don't exist or can't be activated, and entities that need shapes and have none.
- Things may activate each other in a circle. Each reacts once a tick at most.

### Doors that stay open

    entity door     name hall  move "0 0 2.3"  wait 0.5
    entity trigger  min "-1 -2 0"  max "3 2 2.4"  target hall  holds true  left bell
    box min 0 0 0  max 1.6 0.2 2.4  texture metal  entity hall

This door opens when the first player enters the area, and its `wait` begins when the last one has left it, or has left the game. Use it for a door with people in its way, or for a plate on the floor.

- With `holds`, a trigger keeps any `door`, `lift`, `swinging_door` and `lever` among its `target` at the other place. One that closes meanwhile comes back. Everything else is activated once, when the first player enters.
- One whose own `wait` is negative stays open afterwards.
- Several triggers can hold the same door. It closes when nobody is in any of them.
- The `delay` of the trigger also counts before it holds something, and after its `wait` it holds again for whoever is still there. If its `wait` is negative, it holds only until the area is empty for the first time.
- `left` works with and without `holds`. It starts once for each time that the trigger has worked.

### Trains on paths

    path rails  at 0 0 0 radius 10  at 30 0 0 radius 10  at 30 30 2 radius 10  at 0 30 0 radius 10  closed
    entity train  name tram  path rails  speed 8  axles 3  runs true
    box min 10 -1.2 0.4  max 16 1.2 0.6  texture metal  entity tram
    entity stop  path rails  at "28 15 0"  wait 5  target bell
    entity stop  path rails  at "0 15 0"   wait 5

With a `path`, a train follows a [path](#paths) through its bends and over its hills, and turns with it. Its speed changes evenly when it starts and when it brakes.

- **Where the map puts it:** at the place of the path that is nearest to the middle of its lower side. Draw the path at the height of the rails, and the shapes of the train above it. They must look along the path there, so a straight part is the best place. Everything keeps its distance from the path, so a train beside it stays beside it.
- **Stops:** each `stop` with the same `path` and a place near it, `at`, is one of this train's. Their order is that along the path, so `first`, `next` and `move` mean nothing here. The train stops with its middle beside that place. A stop whose `wait` is 0 is passed without braking, but activates its `target`.
- **Activating it** starts it. While it goes, it lets it stay at the next stop that it can still brake for, also one where it would not wait. If its path has no stops, it brakes at once, but gently.
- **Around a path that is `closed`**, it goes on forever. At the end of another one, `ends` says what it does.
- **If someone in its way has no room**, it stays where it is, and goes on by itself as soon as there is room.

| Property of a `train` | Default | Meaning |
|---|---|---|
| `path` | none | Name of the path |
| `speed` | 3 | Metres per second, up to 36 |
| `gain` | 1 | How many metres per second faster it gets each second, and how many slower when it brakes, from 0.01 to 100 |
| `faces` | `everywhere` | How it turns: `everywhere` also tilts it on hills, `sides` keeps it level, as a tram with a flat floor or a boat, and `nowhere` only moves it, as a gondola |
| `axles` | 0 | How many metres there are between its two axles, which then both stay on the path, so that a long wagon turns smoothly. 0 is for its middle alone. |
| `ends` | `stay` | At the end of the path, `stay` until it is activated, and then go back, or `return` by itself |

| Property of a `stop` | Default | Meaning |
|---|---|---|
| `path` | none | Name of the path |
| `at` | `"0 0 0"` | A place near the path |

**Room for players:** the box around a player never turns, so it needs more room in a wagon that stands at an angle. Riders for whom a corner gets too narrow step aside to the nearest place with room, up to 0.6 metres away. Make aisles and doors at least 1.2 metres wide. Keep bends wide and hills gentle where players stand: one that climbs more than 45 degrees lets them slide.

#### Trains of several wagons

    path rails  at 0 0 0 radius 10  at 60 0 0 radius 10  at 60 30 2 radius 10  at 0 30 0 radius 10  closed
    entity train     name engine  path rails  speed 8  axles 3  runs true
    entity follower  name wagon   leader engine
    entity follower  name last    leader wagon
    box min 35 -1.2 0.4    max 40 1.2 0.6    texture metal  entity engine
    box min 29.5 -1.2 0.4  max 34.5 1.2 0.6  texture metal  entity wagon
    box min 24 -1.2 0.4    max 29 1.2 0.6    texture metal  entity last

Each `follower` goes where its `leader` goes, but further behind on the same path, so a long train bends through a curve. Draw all wagons along a straight part of the path. They then keep the distances they have there. A wagon has its own shapes, models and scripts, like any other entity.

| Property of a `follower` | Default | Meaning |
|---|---|---|
| `leader` | none | The one it follows: the train, or another follower. So each wagon can name the train, or the wagon before it. Anything that a script moves [along a path](script-functions.md#follow_path) can lead too. |
| `distance` | 0 | How many metres it is behind its leader along the path, from middle to middle. 0 is for as far as they are apart when it begins to follow, so where the map puts both. With another number, the wagon can be drawn anywhere on the path, and jumps to its place. A negative number puts it in front. |
| `axles` | 0 | As of a `train`. 0 is for that of its leader. |
| `faces` | `leader` | As of a `train`, or `leader` to turn in the same way as its leader |

- **All or nothing:** if someone in the way of one wagon has no room, all of them stay, and go on together.
- **On an open path**, the train stops early enough that every wagon stays on it. So leave room for the whole train behind its first stop, and after its last one.
- **In the game**, a script takes a wagon off with `set(wagon, "leader", nil)`. It rolls on and brakes as gently as its train does, and those that follow it do the same. `set(wagon, "leader", train)` puts it on again, at the distance they have then. If the leader is removed, its followers brake too.
- **A script can drive** shapes of a type of its own instead of a `train`. On a closed path, [`follow_path`](script-functions.md#follow_path) without a distance goes round and round, backwards with a negative speed, until another call says where to stop. [`path_speed`](script-functions.md#path_speed) tells how fast they are, and [`path_closed`](script-functions.md#path_closed) whether a path is closed.
- **To begin anew**, [`put_on_path`](script-functions.md#put_on_path) puts such shapes somewhere else on a path at once, with all their wagons. Nobody is taken along: riders stay where they are and fall to the ground, and a wagon waits to appear where a player stands.
- **Between two wagons**, players can step from one to the next if the gap is less than about 0.8 metres. In a bend, it gets wider at the outer side and narrower at the inner side. Whoever falls into it is pushed along or stops the train.

`compile-map` lists wagons that are in each other, if the path leads along the X or Y axis there (a load that stands on its wagon, or something beside it, is not in it), a path that is too short for its train, wagons that follow each other in a circle, and a leader without a path.

#### Switch tracks

    path main  at 0 0 0  at 90 0 0
    path side  at 0 0 0  at 50 0 0 radius 10  at 50 -40 0
    entity train  name engine  path main  speed 8  axles 3  runs true
    box min 10 -1.2 0.4  max 16 1.2 0.6  texture metal  entity engine

Draw a path for each way that a train can take, and let them lie on each other where they share the track. A script then lets the train take another one with `set(train, "path", "side")`, for instance when a player pulls a lever. A moving train goes on without a jerk and as fast as before, and a standing one is ready for its next start.

- **It changes as soon as all of it, with every wagon, is where both paths are the same.** Until then it goes on along its old path, so nothing happens if it is already past the points, and a train on a closed path takes the other way on its next round. If the paths are the same nowhere, it never changes.
- **The same** is what is less than 1 cm apart and leads the same way, so give both paths the same points and radii there. The shared part must be longer than the train, and some metres more, so that players far away hear in time which way it takes.
- **Back again** works too, also for a train that goes backwards: where the paths come together, it returns to the first one.
- **Rails** are needed only once where the paths are the same. [`lay`](commands.md#change-a-path) leaves them out there for the second path by itself. By hand, give one of them `from` and `to`.
- **Stops** belong to one path. Put one on each path for a station where trains on both are to stop.
- **Shapes that `follow_path` moves** change in the same way. [`path_shared`](script-functions.md#path_shared) tells whether they can, because otherwise they are put on the nearest place of the other path at once.

Nothing about rails or levers is built in: the lever, a signal and blades that move are up to the map and its scripts.

#### What is checked

`compile-map` lists a `path` that doesn't exist, a train, a follower or a stop more than 5 metres away from its path, a path that is shorter than `axles`, and a bend whose radius is smaller than `axles`. It also tries the whole path, and says where the shapes of the train would go through others: `the train goes through the shape on line 41 from 12.3 m to 14.0 m on its path "rails", first near 12.3 0 0`. Its own rails don't count, nor anything less than 5 cm deep, or shapes that move. Such a train passes through the wall in the game, but the players in it can't.

- **A train** is always tried, and so is every other type that says itself where it goes. An entity with shapes and a `path` whose type comes from a script is tried if that script calls [`follow_path`](script-functions.md#follow_path) or [`put_on_path`](script-functions.md#put_on_path) anywhere. It then goes from one end of the path to the other, turns as `follow_path` does by itself, and takes `axles` and `faces` from properties with these names if the type has them. Any other type is not tried, because its `path` can mean something else, such as the track that a barrier stands across.
- **Other paths that it can take** are tried too, if something can lead it there: each one that is the same as its own, as [switching tracks](#switch-tracks) needs it, somewhere with room for the whole train, and from there each one that is the same as that. The warning then says `on another path that it can take, "side"`. The rails of all these paths don't count.
- **Something can lead it there** if a script names the path in `set(train, "path", "side")`, `follow_path` or `put_on_path`; with `self` as the entity, that counts only for the type of that script. It also can if another entity names the train in a property and the path in one that [means a path](script-functions.md#means), such as a lever with `train engine  branch side`, and the script of its type sets a `path`. Two trains that only share a track, with nothing to switch them, are each tried on their own path alone.
- **A path that shares no track with it** is only tried if the entity names it in another property that [means a path](script-functions.md#means), such as a `siding` of a type of your own.
- **What scripts work out while the game runs** is not found out, such as the name of a path that one puts together. To try such a path, name it as the `path` for a moment.
- **At most 10 places** are listed for one entity and 60 for the map. A last warning then says that some were left out.

This draws a closed path, lays rails, and puts a small train and a stop on them:

    isotope-editor change-things --folder my-game --map maps/start.map --steps '[
        { "add": ["path loop  at 0 0 0 radius 6  at 20 0 0 radius 6  at 20 20 0 radius 6  at 0 20 0 radius 6  closed"] },
        { "paths": ["loop"], "lay": { "set": "rails" } },
        { "add": ["box min 8 4 0  max 12 6 0.3  texture metal"] },
        { "new": 2, "make_entity": { "type": "train", "name": "tram",
            "values": { "axles": 2.5, "speed": 6, "runs": true } } },
        { "names": ["tram"], "put_on": { "path": "loop" } },
        { "add": ["entity stop  name market  path loop  at \"20 10 0\"  wait 5"] }
    ]'
    isotope-editor compile-map --folder my-game --map maps/start.map

In the window, [the same takes a few clicks](editor.md#let-a-train-ride).

### Things that turn

    entity swinging_door  name hall   touch true
    entity lever          name pump   axis "0 1 0"  target fan
    entity wheel          name valve  axis "1 0 0"  target gate
    entity rotor          name fan    speed 240
    box min 0 0 0      max 1.2 0.1 2.2    texture door   entity hall
    box min 3 0 1      max 3.1 0.1 1.5    texture metal  entity pump
    box min 5 0 1      max 5.1 0.6 1.6    texture metal  entity valve
    box min 7 0 3      max 9 0.2 3.05     texture planks entity fan
    entity door           name gate   wait -1
    box min 0 5 0      max 2 5.2 2.5      texture metal  entity gate

| Type | What it does | Can be activated |
|---|---|---|
| `swinging_door` | Swings open away from the player who uses or touches it, waits, and closes | yes |
| `lever` | Turns to its other end with each use, and activates its targets there | yes |
| `wheel` | Turns while a player holds the use key, and activates its targets when it is fully turned | no |
| `rotor` | Turns on and on. Activating it stops it, or starts it again. | yes |

All of them need shapes. Angles are in degrees, and go to the left when you look against the `axis`, so from above for an upright one. Negative angles go to the right.

| Property | Default | Meaning |
|---|---|---|
| `axis` | `"0 0 1"` | The direction of the line that it turns around. Upright for doors, and level for what hangs on a wall like a steering wheel. |
| `hinge` of a door or lever | `"0 0 0"` | A place in the map on this line. With `"0 0 0"`, it is in the middle of one end of the longest side across the axis: the one with the lower coordinate. |
| `center` of a wheel or rotor | `"0 0 0"` | The same, but with `"0 0 0"` it is the middle of the shapes |
| `speed` | 180, or 90 for a rotor | Degrees per second. No part goes faster than 36 metres per second. |
| `angle` | 90 for a door, 60 for a lever, 360 for a wheel | How far it turns. A wheel can turn around several times. |
| `both_ways` | `true` for a door, `false` for a lever | Whether it turns away from the player who starts it. If not, or if nobody is there, it turns by `angle`. |
| `wait` | 3 for a door, -1 for a lever or wheel | Seconds until it turns back. If negative, a door or lever stays until it is used again. So does a wheel where players let go of it, and once it is fully turned, the next one who holds it turns it back. |
| `target` | none | Names of what it activates when it gets to an end. A rotor has none. |
| `tells_at` | `both`, or `away` for a wheel | At which end it does: `away` from where the map puts it, back at `home`, or `both` |
| `use` | `true` | Whether players start it with [the use key](#the-use-key). A rotor has no such property. |
| `touch` | `false` | Whether players also start a door or lever by touching it |
| `on` of a rotor | `true` | Whether it turns at first |
| `settle` of a rotor | 1 | Seconds until the [wind that it switches](#switch-wind-conveyors-and-currents) is as strong as it should be |

- For a line through the place 0 0 0 itself, write another place on it, such as `hinge "0 0 1"` for an upright one.
- A door with two leaves is two entities, each with its `hinge` at its own side. Give one of them a negative `angle`, and let a trigger, or a button, activate both. They open away from whoever did that.
- If someone has no room, a door or lever turns back, and a wheel or rotor waits a moment. Nobody is ever left inside.
- Players who stand on something that turns go and look around with it.
- Like doors, they pass through walls. So a door can have its hinge inside the frame.
- Something that is activated at both ends, such as a door with a negative `wait`, opens with the lever and closes with it.

### Teleporters

    entity teleporter  name cellar  min "4 0 0"  max "5 1 2"  exit "20 3 -4"  facing 90

Whoever enters the area is at the `exit` at once. Others see them disappear and appear, and never on the way. Activating a teleporter turns it off, or on again.

| Property | Default | Meaning |
|---|---|---|
| `min`, `max` | none | Two corners of the area |
| `exit` | `"0 0 0"` | Where the middle of their feet arrives |
| `facing` | 0 | Where they look then, in degrees: 0 is +X, and 90 is +Y. They look as far up or down as before. |
| `turns` | `true` | Whether they look along `facing`. If not, they look where they did before. |
| `keep_speed` | `false` | Whether they go on as fast as before, without the speed of a lift under them. Their speed turns with their look. If not, they arrive standing still. |
| `on` | `true` | Whether it works at first |
| `target` | none | Names of what it activates whenever it puts someone elsewhere |

- While a shape or another player is at the exit, nothing happens, and whoever waits in the area can walk away. They go as soon as there is room. So of two players who enter together, the second goes when the first has left the exit.
- Players hold on to what they carry, and let go of what they pull or turn.
- The exit must not be in the area of a teleporter, or whoever arrives is sent on again and again. `compile-map` lists such exits. For a way back, put the exit beside the other teleporter, half a metre or more from its area.
- Scripts do the same with [`teleport`](script-functions.md#teleport), for a place or a condition of their own.

### Things that break

    entity breakable  name pane  touch true
    box min 1.5 -3.5 0  max 5.9 -3.46 2.6  texture glass  entity pane

![A stack of crates that has just burst into boards](screenshots/breaking-crate.png)

- Each shape breaks into 6 to 36 pieces, more the larger it is. They fall, bounce, stay on floors and on slopes up to 45 degrees, and shrink away after 4 to 7 seconds.
- The [`surface`](materials.md#settings) of its material decides what the pieces look like: `wood`, `glass`, `metal` or `stone`, and stone for anything else. The engine's own textures have one. `pieces` chooses for all shapes of the entity.
- There are 256 pieces at most. When more things break, the oldest pieces disappear.
- What a `breakable` was is gone for good. A script can let something come back whole, with [`shatter`](script-functions.md#shatter) and `show`: `examples/crossfire/scripts/fragile.luau` does.
- Pieces are only for show. Players walk through them, each sees slightly different ones, and who joins later sees only that the object is gone.

### Things to push and carry

    entity pushable  name crate
    box min 2 0 0  max 3 1 1  texture crate fit  entity crate
    entity pushable  name can  carry true
    box min 4 0 0  max 4.4 0.4 0.5  texture metal  entity can

- Players **push** it by walking against it, and **pull** it by holding E while they walk back. Several players push together, up to twice as fast.
- With `carry true`, E **picks it up** instead. E sets it down again, and the action `throw` of [the controls](controls.md) **throws** it. Without a file of controls, that is the left mouse button. Each side must be at most 0.8 metres long, or players can only push it. It can't be let go inside a wall or a player.
- It falls, floats, can be stacked, and rides on lifts and trains, which push it out of their way. A door or lift that can't turns around, as with a player.
- It gets over edges of up to 5 cm and up slopes of less than 45 degrees, but not up steps. It never turns by itself, unless it [says `turns true`](#things-that-tip-over-and-roll).
- What a player carries turns with them, so that they always see the same side of it. This is only for show: for the server it stays as the map puts it. When it is let go, it turns on to the nearest quarter turn at which its solid shapes are in the same place as before. For a cube that is any quarter turn, for a plank half a turn, and for something with a different shape on each side only the way the map puts it.
- For walls and other things it is a box, the smallest around all its shapes. So avoid `turn`.

| Property | Default | Meaning |
|---|---|---|
| `speed` | 2.5 | How fast one player pushes it, in metres per second, up to 20 |
| `carry` | `false` | Whether players pick it up instead of pulling it |
| `throw_action` | `throw` | The [action of the game's own](controls.md) that throws it. In a game without this action, players can only set it down. `compile-map` warns if the map writes a name that the controls don't have |
| `throw` | 8 | How fast it flies when thrown, in metres per second, up to 30 |
| `floats` | `true` | Whether it floats in [water](#water) or sinks |
| `turns` | `false` | Whether it turns freely, [as below](#things-that-tip-over-and-roll) |
| `use` | `true` | Whether players see that E does something with it |

The server alone calculates where it goes. Players with a slow connection see it start a moment later.

#### Things that tip over and roll

    entity pushable  name barrel  turns true
    box min 2 0 0  max 2.5 0.5 1.2  texture metal  entity barrel

With `turns true`, something to push turns freely: it tips over when its middle is beyond a ledge, rolls down stairs, leans against walls and falls off a stack. What is pushed, carried and thrown works as above, and [players who have fallen](script-functions.md#player_fall) lie on it and are pushed by it. Otherwise:

- Its real shapes count, not the box around them. Everything of it that is solid belongs to it, also [solid models](models.md), up to 32 shapes.
- Players push it at the height of its middle. So a tall thing tips over, and a low one slides.
- Who stands on it comes along, but weighs nothing. Nothing tips over because of a player on its edge.
- It never goes into a player. If one is in its way who has no room, it stops and waits until they leave.
- When someone picks it up, it is upright in front of them. Thrown things spin, and what is set down stands.
- In water, it floats with its middle at the surface, or sinks. It doesn't roll over there to float on its broad side.
- A door or lift without room for it turns around, but squeezes it by a few centimeters first.
- What stays upright can stand on it. Then it weighs nothing, and has no hold where that tips over.
- At most 208 of them turn at the same time. More stay upright.
- At rest, they cost nearly nothing. While they move, a heap of many costs the server much more than things that stay upright.

This needs the module `rigid_small`, which the programs of the engine have. In a game without it, they stay upright.

### The use key

Players press E, or [the key that the game or they themselves chose](controls.md), to use the `button`, `door`, `lift` or [thing that turns](#things-that-turn) that they look at, if it says `use true`. Write `touch false  use true` for a button that only works with the key.

- Players need not aim well. If they look at nothing that can be used, the key takes what says `use true` and is closest to where they look, up to 45 degrees away.
- It must be within 2 metres of their eyes, which are 1.63 metres above their feet.
- Shapes in the way hide it, also fences, glass and closed doors. Other players don't.
- The server decides what a player reaches, so a changed game can't reach further.
- The name of the key, such as **E**, below the crosshair shows that the key reaches something. It lights up as soon as the key is pressed, before the server has answered. Players can [turn it off](projects.md).
- Each press counts once, however long the key is held, except for a `wheel`. A door with a negative `wait` opens with one press and closes with the next.

### Sounds

Everything that moves is heard when it starts and stops, and so is a `button` that reacts, if the project has [the files for it](assets.md#sounds). For other sounds, a map has three entities. They play `.wav` files from the folder `sounds`, named without the ending:

    box min 2 -0.1 1  max 2.3 0 1.3  texture crate  entity start
    entity button  name start  target fan  use true
    entity sound_source  name fan  origin "4 2 2"  sound hum  distance 12  volume 0.6
    entity sound_area  name outside  min "-40 -40 -5"  max "40 40 30"  sound rain  volume 0.5  fade 3
    entity sound_area  name hall  min "0 0 0"  max "8 6 4"  echo 0.6
    entity random_sound  name drips  min "1 1 0"  max "7 5 0"  sound "drip-1 drip-2"  least 2  most 8

- **A `sound_source`** goes on without a pause, such as this fan, which the button switches. With a `carrier`, such as a lift or a wagon, it moves along.
- **A `sound_area`** is heard all around by players whose ears are in it, and everything else echoes there as much as `echo` says. Where several overlap, only the smallest counts. So this hall has its echo, but no rain, although it lies in the larger area. Going from one to another fades both.
- **A `random_sound`** plays again and again, each time at another place between `min` and `max` and after another pause. For a sound that always comes from the same place, write that place for both.

Activating one turns it on or off. A script can change all their properties with `set`, also while they are heard.

| Property | Default | Meaning |
|---|---|---|
| `sound` | none | The file in `sounds`, without `.wav`: small letters, digits, `-` and `_`, at most 32. A `sound_area` needs none. A `random_sound` can have several with spaces between them, and chooses one each time. |
| `origin` | `0 0 0` | Where a `sound_source` without a carrier is |
| `carrier` | none | An entity with shapes that takes a `sound_source` along. The sound comes from their middle, and ends when the carrier is hidden or removed. |
| `min`, `max` | `0 0 0` | The lowest and highest corner of a `sound_area` or `random_sound` |
| `distance` | 22 | How many metres away a `sound_source` or `random_sound` becomes silent, up to 1,000 |
| `volume` | 1 | From 0 to 1, for a `sound_source` or `sound_area` |
| `echo` | 0 | From 0 for none to 1 for that of a huge hall |
| `fade` | 0.5, or 1 for a `sound_area` | How many seconds they take to come, to go and to change, up to 60 |
| `least`, `most` | 5, 15 | The shortest and longest pause of a `random_sound` in seconds, from 0.1 to 3,600 |
| `on` | `true` | Whether it is heard |

- 128 sounds can go on at once in a map, with those of scripts, and there can be 128 areas. Each player gets the 16 sounds and 12 areas that matter most where they are.
- Players who join later and saved games have them too.
- The sound room in the lab of `examples/showcase` has one of each. In `examples/last-train`, rain falls on the yard, each hall and tunnel sounds different, and two fans hum only while they turn.
- [Scripts](scripts.md#an-alarm) can play sounds at any time, and [`set_sound`](script-functions.md#set_sound) gives one that goes on to players and to what moves or flies.

### Music

    entity music  name theme  track theme  on false

Everyone hears `music/theme.ogg`, a [file of the project](assets.md#music), again and again. Activating the entity, for example with a button, turns it on or off. Of several that are on, the one that was turned on last plays. A script can change `track` and `on` with `set`.

| Property | Default | Meaning |
|---|---|---|
| `track` | `theme` | The file in the folder `music`, without `.ogg`: small letters, digits, `-` and `_`, at most 32 |
| `on` | `true` | Whether it plays |

A player who joins hears it from the beginning, so not everyone is at the same place in it.

### Lamps

    light at 0 0 2.8  radius 8  entity hall
    light at 4 0 2.8  radius 8  entity hall
    entity lamp    name hall   pattern zzzazzaz
    entity button  name start  target hall  use true
    box min 2 -0.1 1  max 2.3 0 1.3  texture crate  entity start

A `lamp` switches every [light](#light) that names it, here two at once. Activating it, for example with a button, turns them on or off. A script can change `on` and `pattern` with `set`.

| Property | Default | Meaning |
|---|---|---|
| `on` | `true` | Whether it shines |
| `pattern` | `z` | How bright it is while it is on: 1 to 32 letters, from `a` for dark to `z` for as bright as the map says. Each lasts a tenth of a second, and after the last one it begins again. So `zzzazzaz` flickers, and `aaaaazzzzz` blinks once a second. |

- It needs no shapes. If it has some, such as the lamp that people see, they glow as much as it shines, and light up their surroundings as [shining surfaces](#light) do.
- The light that surfaces pass on changes with it, and so does the light on players, models and whatever moves. Everyone sees the same, also who joins later or loads a saved game.
- Lights can name up to 64 entities in a map. Each lamp takes memory of its own for every place that it reaches, so `radius` should be no larger than needed.
- A light can also name an entity of another type, such as a door. It then stays on until a script calls [`set_shine`](script-functions.md#set_shine), and goes out when the entity is removed, for example because it breaks.

### Lights that move

    entity lift  name cabin  move "0 0 4"
    box min 0 0 0  max 2 2 0.2  texture metal  entity cabin
    entity moving_light  name bulb  carrier cabin  origin "1 1 2"  radius 6  brightness 3  color "255 220 170"
    entity moving_light  name beam  carrier cabin  origin "2 1 1"  toward "9 1 0"  cone 50  radius 15  on false

A `moving_light` moves along with its `carrier`, such as a lift, a door or a wagon of a train, and turns with it. This lift has two: one that shines all around, and a spotlight that is off at first. Activating one turns it on or off. A script can change all its properties with `set`.

| Property | Default | Meaning |
|---|---|---|
| `origin` | `0 0 0` | Where the map puts it, just as it puts the shapes of the carrier |
| `carrier` | none | An entity with shapes. Without one, the light stays where it is. When the carrier is removed, the light goes out. |
| `color` | `255 255 255` | As for a [`light`](#light) |
| `brightness` | 1 | As for a `light`, up to 100 |
| `radius` | 8 | Where its light ends, from 0.1 to 50 metres |
| `cone` | 0 | Angle of a spotlight in degrees, from edge to edge, up to 170. With 0, it shines all around. |
| `toward` | `0 0 0` | The place that a spotlight points to, before anything moves |
| `on` | `true` | Whether it shines |

- **Use a [`light`](#light) for everything that stays in its place**, with a [`lamp`](#lamps) if it switches or flickers. It is calculated once, so it has soft shadows, lights up its surroundings through the surfaces around it, and costs nothing while people play. A `moving_light` is for what really moves.
- **It casts no shadows**, and nothing passes its light on. Walls end it only roughly, so some of it can show on the other side. Keep `radius` small near thin walls.
- **The editor shows it** where the map puts it, as it is before anything happens. So does a [`screenshot`](commands.md) without moves. One with `on false` is dark there.
- **It costs frame rate.** Keep to a handful in view at once: only the 8 nearest count. A map and its scripts can have 64 that shine at the same time.
- Scripts can also give lights [to players and to what flies](scripts.md#lights).

### Doors that hold light back

    entity door  name gate  move "0 0 2.4"
    box min 0 0 0  max 0.1 1.2 2.4  texture metal  entity gate  shadow

With the word `shadow`, a room behind this door is dark while it is closed, and gets lighter while it opens. This works for everything that moves, turns, breaks or disappears, and for light from lamps, the sun and the sky.

- Only the place where the map puts the shape counts. There it holds light back, and the further it is out of the way, the more light comes through, everywhere at once. It casts no shadow in other places, so the edge of a shadow doesn't move along with a door.
- Light that would have to pass two such entities stays away, even when both are open. So use the word for doors between rooms, and not for two in a row.
- A lamp that switches must itself reach the door with its `radius` to shine through it.
- Shapes of one entity work together, such as both halves of a door that belong to it.
- Lamps that switch and doors that hold their light back can make up to 256 combinations in a map.

## Sizes that matter to players

| What | Metres |
|---|---|
| Player | 0.82 wide, 1.83 high, 0.92 high when ducking |
| Highest step that can be walked up | 0.45 |
| Highest ledge that can be jumped onto | 1.1, or 1.5 by ducking in the air |
| Steepest slope that can be walked up | 45 degrees |
| Running speed | 8.1 in a second, and 2.7 when ducking |
| Way to slide after running, until the player stands still | about 1.6 |

Players slide down steeper slopes. Where such slopes meet and hold a player from several sides, the player can walk and jump as on a floor. A pit deeper than a jump still needs stairs or a ramp.

## Textures

`bricks`, `concrete`, `crate`, `lamp`, `metal`, `planks`, `tiles` and `water`. The engine draws these by code. `lamp` [shines](#light), and `water` is plain, blue and see-through, for [water](#water). In a project, `texture wall` means the [material](materials.md) `materials/wall.toml`, which can make it transparent, glowing or moving. Without such a file it shows the picture `textures/wall.png`, and a file called `bricks.png` replaces the engine's `bricks`. In the same way, `materials/water.toml` replaces the engine's water by that of the game, and so does `textures/water.png`, which is not see-through without a material. The game shows a changed file at once. A missing or broken one shows a pink and black pattern, and `compile-map` lists it.

## Groups

A group is a part of a map that is used more than once. It is a file in the folder `groups` whose name ends in `.group`:

    isotope-group 1
    # The middle of its lower side is at 0 0 0.
    box min -1 -0.5 0  max 1 0.5 0.8  texture planks
    light at 0 0 1.2  radius 4
    entity door  name flap  move "0 0 0.3"
    box min 0.5 -0.5 0.8  max 1 0.5 0.85  texture planks  entity flap

After the first line, it has the same lines as a map, but only shapes, models, water, ladders, forces, lights, sprites, marks, player starts, paths, what follows them, and entities. A shape, model or mark can only belong to an entity in the same file, and the path that something follows must be in it too. A file can have up to 1 MiB, and the limits below apply too.

[The editor](editor.md#use-something-again) and [commands](commands.md#use-a-part-of-a-map-again) save groups and place them. They then copy the lines into the map, move them, and give entities and paths names that are still free. A train brings the path that it names into a group. A copy of it in the same map shares the path instead, unless you copy the path with it. A map doesn't mention the groups that it was made with, and the game never reads them.

## Limits

4 MB a file, 8,192 shapes, 2,048 models from 256 files, 1,024 lights, 256 spawns, 256 textures that need at most 512 MiB of memory together with those of models (24 of the largest size), 8,192 entities with 64 properties each, 1,024 entities with shapes, 256 ladders, waters and forces together, 64 entities that switch them, 2,048 sprites and 2,048 marks, 256 paths with 4,096 points together, 1,024 bytes a value, and 1,000 metres from the middle in each direction. A map with very many shapes and lights close together can also be refused, because its light would take more than about three minutes of one processor core to calculate. That is known within two seconds. The server logs the first 20 warnings about entities, and how many there were.

Materials with the same texture share it, so it counts once. The limit for textures also holds when files change while someone plays: a picture or a model that would pass it is not shown. The old one stays, and the log names the file once for each change. The new one shows as soon as there is room.
