# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Make the four sample weapons that players of the test level can hold.

    blender --background --python-exit-code 1 --python examples/test-level/models/weapons.py

The origin is where the hand holds them, and their front is -Y.
"""

from math import cos, pi, radians, sin
from pathlib import Path

import bpy
from mathutils import Vector

COLORS = {
    "steel": (0.2, 0.21, 0.23),
    "dark": (0.03, 0.03, 0.035),
    "wood": (0.25, 0.11, 0.04),
    "yellow": (0.65, 0.4, 0.03),
    "green": (0.08, 0.13, 0.07),
}


def bar(color, sides, *rings):
    """A bar from ring to ring, in the plane that cuts the weapon into left and right.

    Each ring is its middle (y, z), its width and its height, in metres.
    """
    middles = [Vector((0, y, z)) for y, z, _, _ in rings]
    points = []
    for i, (_, _, width, height) in enumerate(rings):
        along = middles[min(i + 1, len(rings) - 1)] - middles[max(i - 1, 0)]
        up = Vector((0, -along.z, along.y)).normalized()
        for side in range(sides):
            angle = (2 * side + 1) * pi / sides
            aside = Vector((cos(angle) * width, 0, 0)) + up * sin(angle) * height
            points.append(middles[i] + aside / 2 / cos(pi / sides))
    faces = [tuple(range(sides)), tuple(range(len(points) - sides, len(points)))]
    for start in range(0, len(points) - sides, sides):
        for side in range(sides):
            after = (side + 1) % sides
            faces.append((start + side, start + after, start + sides + after, start + sides + side))
    mesh = bpy.data.meshes.new(color)
    mesh.from_pydata(points, [], faces)
    mesh.materials.append(bpy.data.materials[color])
    bpy.context.collection.objects.link(bpy.data.objects.new(color, mesh))


def pistol():
    bar(
        "steel",
        4,
        (-0.155, 0.078, 0.02, 0.026),
        (-0.147, 0.078, 0.028, 0.034),
        (0.04, 0.078, 0.028, 0.034),
    )
    bar("dark", 10, (-0.162, 0.08, 0.015, 0.015), (-0.15, 0.08, 0.015, 0.015))
    bar("dark", 4, (-0.135, 0.054, 0.024, 0.02), (0.036, 0.054, 0.024, 0.02))
    # The handle, its wooden sides, and the end of the magazine.
    bar("dark", 4, (-0.012, 0.05, 0.026, 0.05), (0.018, -0.055, 0.026, 0.046))
    bar("wood", 4, (-0.007, 0.032, 0.034, 0.034), (0.015, -0.046, 0.034, 0.034))
    bar("steel", 4, (0.0175, -0.054, 0.03, 0.052), (0.02, -0.063, 0.03, 0.052))
    # The trigger, and what keeps things away from it.
    bar(
        "dark",
        4,
        (-0.09, 0.05, 0.01, 0.005),
        (-0.082, 0.02, 0.01, 0.005),
        (-0.05, 0.014, 0.01, 0.005),
        (-0.01, 0.022, 0.01, 0.005),
    )
    bar(
        "steel",
        4,
        (-0.05, 0.048, 0.007, 0.008),
        (-0.054, 0.034, 0.007, 0.007),
        (-0.062, 0.024, 0.007, 0.005),
    )
    # The sights.
    bar("dark", 4, (-0.142, 0.098, 0.004, 0.008), (-0.132, 0.098, 0.004, 0.008))
    bar("dark", 4, (0.026, 0.098, 0.02, 0.008), (0.034, 0.098, 0.02, 0.008))
    for y in (0.006, 0.014, 0.022):
        bar("dark", 4, (y, 0.078, 0.03, 0.024), (y + 0.004, 0.078, 0.03, 0.024))


def shotgun():
    bar("steel", 10, (-0.72, 0.075, 0.026, 0.026), (-0.12, 0.075, 0.026, 0.026))
    bar("dark", 10, (-0.722, 0.075, 0.019, 0.019), (-0.71, 0.075, 0.019, 0.019))
    bar("dark", 10, (-0.62, 0.044, 0.026, 0.026), (-0.12, 0.044, 0.026, 0.026))
    bar("steel", 4, (-0.6, 0.06, 0.01, 0.06), (-0.585, 0.06, 0.01, 0.06))
    bar("steel", 4, (-0.7, 0.092, 0.005, 0.01), (-0.69, 0.092, 0.005, 0.01))
    # What the other hand pulls.
    bar(
        "wood",
        8,
        (-0.49, 0.044, 0.04, 0.04),
        (-0.48, 0.044, 0.048, 0.046),
        (-0.33, 0.044, 0.048, 0.046),
        (-0.32, 0.044, 0.04, 0.04),
    )
    # The middle, with the hole where empty shells come out.
    bar(
        "steel",
        4,
        (-0.24, 0.06, 0.03, 0.056),
        (-0.225, 0.06, 0.038, 0.066),
        (-0.05, 0.06, 0.038, 0.066),
        (-0.025, 0.056, 0.032, 0.05),
    )
    bar("dark", 4, (-0.18, 0.07, 0.04, 0.022), (-0.11, 0.07, 0.04, 0.022))
    bar(
        "dark",
        4,
        (-0.13, 0.03, 0.01, 0.005),
        (-0.12, -0.004, 0.01, 0.005),
        (-0.08, -0.01, 0.01, 0.005),
        (-0.05, 0.03, 0.01, 0.005),
    )
    bar("steel", 4, (-0.085, 0.03, 0.007, 0.008), (-0.095, 0.005, 0.007, 0.005))
    # The stock, which the hand holds where it is thin.
    bar(
        "wood",
        8,
        (-0.04, 0.05, 0.032, 0.05),
        (0, 0.008, 0.034, 0.042),
        (0.06, -0.012, 0.036, 0.05),
        (0.14, -0.022, 0.04, 0.085),
        (0.29, -0.034, 0.042, 0.125),
    )
    bar("dark", 8, (0.29, -0.034, 0.043, 0.127), (0.306, -0.035, 0.043, 0.127))


def crowbar():
    # It curves over to the front, and ends flat and wide.
    bend = [radians(angle) for angle in range(0, 181, 30)]
    curve = [(0.05 * cos(angle) - 0.05, 0.4 + 0.05 * sin(angle), 0.022, 0.022) for angle in bend]
    bar(
        "steel",
        6,
        (0, -0.13, 0.022, 0.022),
        *curve,
        (-0.108, 0.37, 0.032, 0.014),
        (-0.122, 0.345, 0.038, 0.004),
    )
    bar(
        "steel",
        6,
        (0, -0.12, 0.022, 0.022),
        (0.004, -0.15, 0.028, 0.016),
        (0.02, -0.19, 0.034, 0.004),
    )
    bar(
        "yellow",
        8,
        (0, -0.1, 0.028, 0.028),
        (0, -0.09, 0.033, 0.033),
        (0, 0.09, 0.033, 0.033),
        (0, 0.1, 0.028, 0.028),
    )


def grenade():
    bar(
        "green",
        12,
        (0, -0.052, 0.03, 0.03),
        (0, -0.044, 0.05, 0.05),
        (0, -0.022, 0.064, 0.064),
        (0, 0.018, 0.064, 0.064),
        (0, 0.038, 0.05, 0.05),
        (0, 0.046, 0.03, 0.03),
    )
    bar("yellow", 12, (0, 0.004, 0.066, 0.066), (0, 0.014, 0.066, 0.066))
    bar("steel", 10, (0, 0.044, 0.026, 0.026), (0, 0.064, 0.026, 0.026), (0, 0.07, 0.018, 0.018))
    # The lever, down the back.
    bar(
        "steel",
        4,
        (-0.01, 0.071, 0.014, 0.004),
        (0.018, 0.071, 0.014, 0.004),
        (0.038, 0.045, 0.014, 0.004),
        (0.041, -0.02, 0.014, 0.004),
    )
    # The pin and its ring.
    bar("steel", 6, (-0.01, 0.057, 0.005, 0.005), (-0.02, 0.057, 0.005, 0.005))
    turns = [radians(angle) for angle in range(0, 361, 45)]
    bar(
        "yellow",
        4,
        *((0.015 * cos(turn) - 0.034, 0.015 * sin(turn) + 0.057, 0.004, 0.004) for turn in turns),
    )


for weapon in (pistol, shotgun, crowbar, grenade):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    for name, color in COLORS.items():
        material = bpy.data.materials.new(name)
        material.use_nodes = True
        material.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (*color, 1)
    weapon()
    bpy.ops.object.select_all(action="SELECT")
    bpy.context.view_layer.objects.active = bpy.context.selected_objects[0]
    bpy.ops.object.join()
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.normals_make_consistent()
    bpy.ops.object.mode_set(mode="OBJECT")
    bpy.ops.object.shade_smooth_by_angle(angle=radians(40))
    file = Path(__file__).resolve().parent / f"{weapon.__name__}.glb"
    bpy.ops.export_scene.gltf(filepath=str(file), export_format="GLB")
