# Models

A model is a shape from a 3D program, such as a chair. The crate `model_gltf` reads glTF Binary files (`.glb`), which Blender and most other programs can write. So far models can't move, and maps can't use them yet. [The design](architecture.md#models-and-animation-from-blender) says what is planned.

## From Blender

1. Choose File > Export > glTF 2.0, with the format glTF Binary (.glb).
2. Save it in the folder `models` of the project.
3. Look at it:

       isotope-editor screenshot-model --folder my-game --model models/chair.glb --output my-game/chair.png

A model has the same size and the same axes as in Blender: one unit is one metre, +Z is up, and its front is -Y. The point where all axes are 0 is its origin. `--facing` and `--pitch` show it from other sides. The result also says how large it is, how many triangles it has and what its materials are called.

## What is read

| In the file | In the engine |
|---|---|
| Objects, one inside the other | One model, with every object at its place |
| Normals | Smooth or flat shading. Without them, every triangle is flat. |
| Base color and its picture | The texture of the material. Only this picture is read. |
| Alpha mode | None, cut out or blended, as in [materials](materials.md) |
| Name of a material | Kept. What is not a letter, digit, `-` or `_` becomes `_`: `Metal.001` is `Metal_001`. |
| Cameras, lights, vertex colors, other pictures and settings of materials | Ignored |

Only the front of a triangle is drawn, whatever the file says. If something looks open, turn its faces around in Blender, or give it a second side.

## What is refused

The command says why, and what to do about it.

- More than 50,000 triangles or 64 materials
- Pictures larger than 2048 x 2048, or with more pixels together than two of those. The project's [`texture_size`](projects.md#project-settings) then makes them smaller, as for textures.
- Pictures that are not PNG. JPEG is not supported yet.
- Pictures that the material moves, turns or scales, with a Mapping node in Blender. Change the UV map instead.
- Skeletons, animations and shape keys. They are not left out silently, because the model would look wrong.
- Lines, loose points and triangle strips, compressed files, and files that need others beside them
- Anything further than 1000 metres from the origin
