# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Export the saved player and share it with `examples/crossfire` and `examples/last-train`.

    blender --background --python-exit-code 1 --python examples/showcase/models/player.py
"""

from pathlib import Path
from shutil import copyfile

import bpy

models = Path(__file__).resolve().parent
bpy.ops.wm.open_mainfile(filepath=str(models / "player.blend"))

# Join only in memory. Give each face the centre of its material's texel.
bpy.ops.object.select_all(action="DESELECT")
for obj in bpy.context.scene.objects:
    if obj.type == "MESH":
        obj.select_set(True)
bpy.context.view_layer.objects.active = bpy.data.objects["player"]
bpy.ops.object.join()
mesh = bpy.context.object.data
width = 1 << (len(mesh.materials) - 1).bit_length()
palette = bpy.data.images.new("player", width=width, height=1)
pixels = []
for material in mesh.materials:
    shader = material.node_tree.nodes["Principled BSDF"]
    r, g, b, _ = shader.inputs["Base Color"].default_value
    # Match the conversion of solid colors in model_gltf.
    pixels.extend([r ** (1 / 2.2), g ** (1 / 2.2), b ** (1 / 2.2), 1])
palette.pixels[:] = pixels + [1] * (4 * width - len(pixels))
palette.pack()
uv = mesh.uv_layers.new()
for face in mesh.polygons:
    for index in face.loop_indices:
        uv.data[index].uv = ((face.material_index + 0.5) / width, 0.5)

suit = bpy.data.materials.new("player")
suit.use_nodes = True
nodes = suit.node_tree.nodes
texture = nodes.new("ShaderNodeTexImage")
texture.image = palette
texture.interpolation = "Closest"
suit.node_tree.links.new(texture.outputs["Color"], nodes["Principled BSDF"].inputs["Base Color"])
mesh.materials.clear()
mesh.materials.append(suit)

bpy.ops.export_scene.gltf(
    filepath=str(models / "player.glb"),
    export_format="GLB",
    export_animation_mode="ACTIONS",
    export_def_bones=True,
    export_force_sampling=True,
)
for project in ("crossfire", "last-train"):
    folder = models.parents[1] / project / "models"
    for name in ("player.glb", "player.hitboxes.toml"):
        copyfile(models / name, folder / name)
