# Materials

A material says how a surface looks and what it is made of. It is a text file in the `materials` folder of a [project](projects.md). This is a complete one, `materials/water.toml`:

    texture = "water"             # the picture textures/water.png
    transparency = "blended"
    scroll = [0.1, 0.05]
    surface = "water"

A map uses it by its name: `water min 0 0 -1 max 4 4 0 texture water`, or `box` for something solid.

If there is no material with that name, the map shows the picture with that name as it is. So a texture needs a material only if something about it is special. The engine's own `water` is the only one that is see-through without a material. This file replaces it. A picture `textures/water.png` alone replaces it too. It is then a picture like any other: not see-through, with no `surface`, and a box of it keeps light out.

## Settings

Only `texture` is required.

| Setting | Value | Without it |
|---|---|---|
| `texture` | Name of the picture, without its folder and ending. The engine's own [textures](maps.md#textures) work too. | |
| `scale` | From 0.125 to 16. 2 makes the picture twice as large as the map says, also with `fit`. | 1 |
| `transparency` | What the alpha channel of the picture does, as below | `"none"` |
| `scroll` | How far the picture moves to its right and down each second, counted in pictures, from -16 to 16 | `[0, 0]` |
| `glow` | Light of its own, from 0 to 1. At 1 the picture looks as it is, even in the dark. | 0 |
| `light` | How strongly it lights up what is around it, from 0 to 1000. A lamp of one square metre needs about 30 to light a room. | As much as it glows |
| `surface` | What it is made of, such as `"metal"` or `"wood"`, for sounds and effects | Nothing in particular |

Names have up to 64 letters, digits, `-` and `_`.

A picture need not be square. But a map shows one copy of it on as many metres across as down, so a picture that is twice as wide as high looks squeezed. The shape decides: `tile 4  tile-v 2` shows it in proportion, 4 metres wide and 2 high, and [`fit`](maps.md#statements) stretches it over each side once. A material can't say this for all its shapes, because its `scale` is one number for both directions.

| Transparency | Meaning | Good for |
|---|---|---|
| `"none"` | Alpha is ignored. | Walls |
| `"cut-out"` | A point is there if its alpha is at least one half. | Fences, grates, leaves |
| `"blended"` | Alpha is the share of the picture, and what is behind keeps the rest. | Glass, water |

![Water that flows under a train](screenshots/water.png)

This water, and a fence, glass, lamps and a glowing reactor, are in [examples/showcase](../examples/showcase).

## See the result

    isotope-editor compile-map --folder my-game
    isotope-editor screenshot --folder my-game --output water.png --time 2

`compile-map` lists every mistake with its file, its line and a fix. `--time` is how many seconds textures have been scrolling. While the game plays the project, it shows changed materials at once. A material with a mistake shows a pink and black pattern.

A new file for a name that had none only appears when the map is opened again. The same is true for the light in the map, which depends on the `transparency`, the `light` and the average color of its materials.

## Transparent surfaces

- They are solid, so players do not walk through glass. A pool or a canal is not a box but the statement [`water`](maps.md#water), which uses the same materials.
- Light passes through them. Glass gives it the average color of its picture, as far as its alpha says: red glass with an alpha of one half lets through all red light and half of the rest. A `cut-out` surface lets through as much as it has holes, evenly, so a fence throws a light shadow without its wires. Each shape counts once, however thick it is.
- Blended surfaces are drawn after everything else, from the furthest to the nearest. What counts for each side of a shape is the distance from the camera to its middle. This goes wrong where they reach through each other, or where a small one is close to a much larger one. Making the large one of several shapes helps.
- Two shapes that touch and have the same transparent material look like one, without a seam.
- Prefer `cut-out` where it is enough: it costs less and is always in the right order.
- Thin parts of a cut-out picture can disappear far away, where they are smaller than a pixel.

## Surfaces for sounds and effects

`Physics::move_player` returns what the player stands on as a number, the position of the name in `Map::textures`. The physics knows nothing else about materials. `Client::stands_on` and `Scene::made_of` turn the number into the `surface` of the material, and `run-game` shows it after each move. The engine's own textures are `stone`, `wood` or `metal`, and its water is `water`.

A project can give a surface sounds of its own. The file `surfaces/metal.toml` is for everything whose material has `surface = "metal"`:

```toml
[sounds]
footstep = "footstep-metal"
footstep-right = "footstep-metal"
bullet-hit = "clang"
```

On the left is a sound that would play, and on the right the one of `sounds` that plays there instead, here `sounds/footstep-metal.wav`. Up to 64 are possible. A sound without a line here, and every sound on a surface without a file, plays as usual. This counts for:

- The [events in the animations of players](models.md#a-file-about-the-animations), such as steps. What is below the player decides, also a door, a lift or a train. In water, its surface does. On models, in the air and on other players the usual sound plays.
- Sounds that a script plays with [`play_sound`](script-functions.md#play_sound) and the material that it hit, as [`trace`](script-functions.md#trace) and [`player_trace`](script-functions.md#player_trace) return it. The server doesn't need the file for it.

`check-project` warns if a surface names a sound that is missing.

`wood`, `glass`, `metal` and `stone` also decide [what something breaks into](maps.md#things-that-break). Any other name is allowed.

## For programs

The crate `material_toml` has the importers for materials and surfaces, and `content::material` finds what a name in a map means. Renderers get only the fixed description in `render_api::Material`. To add a setting:

1. Add it to `assets::Material`, and raise `FORMAT` there.
2. Read it in `material_toml`, and raise the version of the importer.
3. If it changes the picture, add it to `render_api::Material` and draw it in every renderer.
4. Add it to `backends_draw_every_material_setting_the_same`, which compares the renderers.
