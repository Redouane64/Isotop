# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes flag.blend and beacon.blend, which show animations without bones. Afterwards,
import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/test-level/models/moving.py
"""

from math import pi, sin
from pathlib import Path

import bpy

models = Path(__file__).resolve().parent
FRAMES = 48


def start():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps = 24
    scene.frame_start, scene.frame_end = 1, FRAMES + 1


def material(name, color):
    new = bpy.data.materials.new(name)
    new.use_nodes = True
    shader = new.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1)
    return new, shader


def add(name, points, faces, looks, smooth=False):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(points, [], faces)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    for look in looks:
        mesh.materials.append(look)
    for face in mesh.polygons:
        face.use_smooth = smooth
    return obj


def box(name, low, high, look):
    points = [(x, y, z) for x in (low[0], high[0]) for y in (low[1], high[1]) for z in (low[2], high[2])]
    faces = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
    return add(name, points, faces, [look])


def save(name):
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=str(models / name), compress=True)


def flag():
    """A cloth that waves with shape keys, and a pole that stands still."""
    start()
    yellow, _ = material("cloth", (0.75, 0.42, 0.03))
    dark, _ = material("stripe", (0.03, 0.05, 0.08))
    metal, _ = material("pole", (0.25, 0.26, 0.28))
    box("pole", (-0.03, -0.03, 0), (0.03, 0.03, 3), metal)
    columns, rows = 12, 6
    width, height, top = 1.5, 0.9, 2.9

    def points(time):
        def place(column, row):
            along = column / columns
            # It hangs on the pole, and moves more towards its end.
            wave = 0.16 * along * sin(2 * pi * (1.3 * along - time) + row * 0.25)
            return 0.03 + along * width, wave, top - height + row / rows * height - 0.1 * along ** 2
        return [place(column, row) for row in range(rows + 1) for column in range(columns + 1)]

    front = [(r * (columns + 1) + c, r * (columns + 1) + c + 1, (r + 1) * (columns + 1) + c + 1,
              (r + 1) * (columns + 1) + c) for r in range(rows) for c in range(columns)]
    # People see it from both sides.
    count = (columns + 1) * (rows + 1)
    back = [tuple(reversed([i + count for i in face])) for face in front]
    obj = add("cloth", points(0) * 2, front + back, [yellow, dark], smooth=True)
    for index, face in enumerate(obj.data.polygons):
        face.material_index = int(index % len(front) // columns in (2, 3))
    obj.shape_key_add(name="Basis")
    steps = 8
    for step in range(1, steps):
        key = obj.shape_key_add(name=f"wave {step}")
        for point, place in zip(key.data, points(step / steps) * 2):
            point.co = place
        length = FRAMES / steps
        for at, value in ((step - 1, 0), (step, 1), (step + 1, 0)):
            key.value = value
            key.keyframe_insert("value", frame=1 + at * length)
    action = obj.data.shape_keys.animation_data.action
    action.name = "wave"
    action.use_cyclic = True
    save("flag.blend")


def beacon():
    """A lamp that turns without bones, and whose light goes on and off."""
    start()
    metal, _ = material("base", (0.2, 0.21, 0.23))
    yellow, _ = material("arm", (0.7, 0.42, 0.04))
    lamp, shader = material("lamp", (0.5, 0.06, 0.02))
    box("base", (-0.22, -0.22, 0), (0.22, 0.22, 0.12), metal)
    box("post", (-0.05, -0.05, 0.12), (0.05, 0.05, 0.3), metal)
    arm = box("arm", (-0.34, -0.06, 0), (0.34, 0.06, 0.1), yellow)
    arm.location.z = 0.3
    for side in (-1, 1):
        light = box("lamp", (-0.07, -0.09, 0), (0.07, 0.09, 0.16), lamp)
        light.parent = arm
        light.location = (side * 0.26, 0, 0.1)
    arm.rotation_mode = "XYZ"
    for frame, turn in ((1, 0), (FRAMES + 1, 2 * pi)):
        arm.rotation_euler.z = turn
        arm.keyframe_insert("rotation_euler", index=2, frame=frame)
    arm.animation_data.action.name = "turn"
    shader.inputs["Emission Color"].default_value = (1, 0.12, 0.03, 1)
    strength = shader.inputs["Emission Strength"]
    for frame, value in ((1, 0), (7, 1.5), (13, 0), (25, 0)):
        strength.default_value = value
        strength.keyframe_insert("default_value", frame=frame)
    lamp.node_tree.animation_data.action.name = "blink"
    actions = [arm.animation_data.action, lamp.node_tree.animation_data.action]
    for action in actions:
        action.use_cyclic = True
        for curve in action.fcurves:
            for key in curve.keyframe_points:
                key.interpolation = "LINEAR"
    save("beacon.blend")


flag()
beacon()
