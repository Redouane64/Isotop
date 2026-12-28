# Map files

A map is a text file. This is a complete one:

    isotope-map 1

    ambient 50 50 60
    light at 0 0 2.8  color 255 240 210  brightness 1.5  radius 10
    spawn at -2 0 0  facing 0

    box min -4 -4 -0.5  max 4 4 0  texture tiles     # the floor
    box min 1 -1 0  max 2 0 1  texture crate fit turn 30

See it with `cargo run -p host -- soft room.png my.map`. Add a camera as `x,y,z,yaw,pitch` to look from elsewhere: `cargo run -p host -- soft room.png my.map 0,0,8,0,-89`.

## Rules

- The first line is `isotope-map 1`. After that, each line is one statement, and their order does not matter.
- `#` starts a comment.
- Distances are in metres. +Z is up, and the floor of a room is usually at height 0.
- Angles are in degrees, counter-clockwise seen from above. 0 points along +X and 90 along +Y.
- Colors are red, green and blue from 0 to 255.
- A mistake stops the map from loading, and the error names the line.

## Statements

| Statement | Values |
|---|---|
| `ambient R G B` | Light that reaches everywhere |
| `light` | `at X Y Z` and `radius` are required. `color` is white and `brightness` is 1 unless given. The light fades to nothing at its radius. |
| `spawn` | `at X Y Z` is where the feet go. Leave as much space as a player needs, or whoever appears there is stuck. `facing` is 0 unless given. A map needs at least one. |
| `box` | `min X Y Z`, `max X Y Z` and `texture NAME` are required. |
| `wedge` | Like a box, with a slope that `rises` to `+x`, `-x`, `+y` or `-y`. |

Boxes and wedges also take:

- `turn ANGLE`: turns the shape around its own middle.
- `tile SIZE`: how many metres one copy of the texture covers. It is 2 unless given.
- `fit`: stretches the texture over each side exactly once.

Shapes are solid, so a room is made of a floor, a ceiling and four walls. Players walk through nothing that you can see.

## Sizes that matter to players

| What | Metres |
|---|---|
| Player | 0.82 wide, 1.83 high, 0.92 high when ducking |
| Highest step that can be walked up | 0.45 |
| Highest ledge that can be jumped onto | 1.1, or 1.5 by ducking in the air |
| Steepest slope that can be walked up | 45 degrees |

## Textures

`bricks`, `concrete`, `crate`, `metal`, `planks` and `tiles`. They are drawn by code in `crates/content` until picture files are supported. Any other name shows a pink and black pattern.

## Limits

4 MB a file, 8,192 shapes, 1,024 lights, 256 spawns, 256 textures, and 1,000 metres from the middle in each direction. A map with very many shapes and lights close together can also be refused, because its light would take too long to calculate.
