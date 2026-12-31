# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Make the wrench that players of the test level can hold.

    blender --background --python-exit-code 1 --python examples/test-level/models/wrench.py

The origin is where the hand holds it, and its front is -Y.
"""

from pathlib import Path

import bpy

bpy.ops.wm.read_factory_settings(use_empty=True)
steel = bpy.data.materials.new("steel")
steel.use_nodes = True
steel.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.35, 0.37, 0.4, 1)
red = bpy.data.materials.new("red")
red.use_nodes = True
red.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.55, 0.05, 0.03, 1)

# The centre and the size of each part, in metres.
for material, place, size in [
    (red, (0, 0, 0.05), (0.03, 0.04, 0.26)),
    (steel, (0, 0, 0.24), (0.022, 0.034, 0.12)),
    (steel, (0, -0.01, 0.32), (0.035, 0.1, 0.045)),
    (steel, (0, -0.045, 0.37), (0.035, 0.03, 0.07)),
    (steel, (0, 0.025, 0.365), (0.035, 0.03, 0.06)),
]:
    bpy.ops.mesh.primitive_cube_add(size=1, location=place)
    bpy.context.object.scale = size
    bpy.context.object.data.materials.append(material)
bpy.ops.object.select_all(action="SELECT")
bpy.ops.object.join()
bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
bpy.ops.export_scene.gltf(
    filepath=str(Path(__file__).resolve().parent / "wrench.glb"), export_format="GLB"
)
