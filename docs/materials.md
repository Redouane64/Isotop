# Materials

A material says how a surface looks and what it is made of. It is a text file in the `materials` folder of a [project](projects.md). This is a complete one, `materials/water.toml`:

    texture = "water"             # the picture textures/water.png
    transparency = "blended"
    scroll = [0.1, 0.05]
    surface = "water"

A map uses it by its name: `box min 0 0 -1 max 4 4 0 texture water`.

If there is no material with that name, the map shows the picture with that name as it is. So a texture needs a material only if something about it is special.

## Settings

Only `texture` is required.

| Setting | Value | Without it |
|---|---|---|
| `texture` | Name of the picture, without its folder and ending. The engine's own [textures](maps.md#textures) work too. | |
| `scale` | From 0.125 to 16. 2 makes the picture twice as large as the map says, also with `fit`. | 1 |
| `transparency` | What the alpha channel of the picture does, as below | `"none"` |
| `scroll` | How far the picture moves to its right and down each second, counted in pictures, from -16 to 16 | `[0, 0]` |
| `glow` | Light of its own, from 0 to 1. At 1 the picture looks as it is, even in the dark. It does not light up anything else yet. | 0 |
| `surface` | What it is made of, such as `"metal"` or `"wood"`, for sounds and effects | Nothing in particular |

Names have up to 64 letters, digits, `-` and `_`.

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

A new file for a name that had none, and the light through a surface whose `transparency` has changed, only appear when the map is opened again.

## Transparent surfaces

- They are solid. Players do not walk through glass or water.
- Light passes through them as if they were not there, and they throw no shadow. Colored light behind stained glass, and the shadow of a fence, belong to [the lighting work](https://github.com/Redouane64/Isotop/issues/19).
- Blended surfaces are drawn after everything else, from the furthest to the nearest. What counts for each side of a shape is the distance from the camera to its middle. This goes wrong where they reach through each other, or where a small one is close to a much larger one. Making the large one of several shapes helps.
- Two shapes that touch and have the same transparent material look like one, without a seam.
- Prefer `cut-out` where it is enough: it costs less and is always in the right order.
- Thin parts of a cut-out picture can disappear far away, where they are smaller than a pixel.

## Surfaces for sounds and effects

`Physics::move_player` returns what the player stands on as a number, the position of the name in `Map::textures`. The physics knows nothing else about materials. `Client::stands_on` and `Scene::made_of` turn the number into the `surface` of the material, and `run-game` shows it after each move. The engine's own textures are `stone`, `wood` or `metal`.

Nothing uses the names yet, so any are allowed.

## For programs

The importer is the crate `material_toml`, and `content::material` finds what a name in a map means. Renderers get only the fixed description in `render_api::Material`. To add a setting:

1. Add it to `assets::Material`, and raise `FORMAT` there.
2. Read it in `material_toml`, and raise the version of the importer.
3. If it changes the picture, add it to `render_api::Material` and draw it in every renderer.
4. Add it to `backends_draw_every_material_setting_the_same`, which compares the renderers.
