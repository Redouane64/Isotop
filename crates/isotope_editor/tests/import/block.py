# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes a block as large as a player, in one color.

    blender --background --factory-startup --python block.py -- <file.blend> <red> <green> <blue>
"""

import sys

import bpy

file, *color = sys.argv[sys.argv.index("--") + 1:]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.mesh.primitive_cube_add(size=1, location=(0, 0, 0.9), scale=(0.6, 0.6, 1.8))
material = bpy.data.materials.new("Paint")
material.use_nodes = True
shader = next(node for node in material.node_tree.nodes if node.type == "BSDF_PRINCIPLED")
shader.inputs["Base Color"].default_value = (*map(float, color), 1)
bpy.context.object.data.materials.append(material)
bpy.ops.wm.save_as_mainfile(filepath=file)
