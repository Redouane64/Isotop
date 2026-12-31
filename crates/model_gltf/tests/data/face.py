# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes face.glb with Blender, and beside it face.json with where Blender itself
puts its points, in frames after the start of its animation.

    pip install bpy==5.3.1
    python face.py <folder>

or

    blender --background --python face.py -- <folder>
"""

import json
import math
import sys

import bpy

FOLDER = sys.argv[-1]
FRAMES = [0, 3, 6, 11, 17, 24]


def surface(name, columns, rows, place):
    """A surface whose points are at `place`, which gets two numbers from 0 to 1."""
    at = [(c / columns, r / rows) for r in range(rows + 1) for c in range(columns + 1)]
    faces = []
    for row in range(rows):
        for column in range(columns):
            a = row * (columns + 1) + column
            faces.append((a, a + 1, a + columns + 2, a + columns + 1))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([place(*point) for point in at], [], faces)
    mesh.polygons.foreach_set("use_smooth", [True] * len(faces))
    return mesh


def add(name, mesh):
    thing = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(thing)
    return thing


def shape(thing, name, move):
    """A shape key that moves each point where `move` says."""
    if not thing.data.shape_keys:
        thing.shape_key_add(name="Basis", from_mix=False)
    key = thing.shape_key_add(name=name, from_mix=False)
    key.value = 0
    for point, moved in zip(thing.data.vertices, key.data):
        moved.co = move(*point.co)
    return key


def animate(owner, name, values):
    for frame, value in values:
        setattr(owner, name, value)
        owner.keyframe_insert(name, frame=frame)


bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.fps, scene.frame_start, scene.frame_end = 24, 1, 25

rig = add("Rig", bpy.data.armatures.new("Rig"))
bpy.context.view_layer.objects.active = rig
bpy.ops.object.mode_set(mode="EDIT")
bone = rig.data.edit_bones.new("head")
bone.head, bone.tail = (0, 0, 0), (0, 0, 1)
bpy.ops.object.mode_set(mode="OBJECT")


def round_face(u, v):
    x, z = u * 2 - 1, v * 2 - 1
    return (x * 0.5, -0.4 * math.cos(x * 1.2) * math.cos(z), 1 + z * 0.7)


face = add("face", surface("face", 8, 8, round_face))
smile = shape(
    face, "smile", lambda x, y, z: (x * 1.2, y, z + x * x * 0.8) if z < 0.8 else (x, y, z)
)
frown = shape(face, "frown", lambda x, y, z: (x, y - 0.1, z - 0.15) if z > 1.4 else (x, y, z))
# It shows a little while nothing moves it.
wide = shape(face, "wide", lambda x, y, z: (x * 1.3, y, z))
wide.value = 0.25
face.parent = rig
face.modifiers.new("Armature", "ARMATURE").object = rig
face.vertex_groups.new(name="head").add(range(len(face.data.vertices)), 1, "REPLACE")
face.location, face.rotation_euler, face.scale = (0.1, 0, 0), (0, 0, 0.3), (1, 0.8, 1.1)

# The same mesh twice, once in a mirror. It hangs on the bone without weights.
eye = surface("eye", 3, 3, lambda u, v: (u * 0.2, -0.05 * u * v, v * 0.1))
eyes = [add("eye.L", eye), add("eye.R", eye)]
blink = shape(eyes[0], "blink", lambda x, y, z: (x, y - z * 0.5, z * 0.1))
for thing, side in zip(eyes, (1, -1)):
    thing.parent, thing.parent_type, thing.parent_bone = rig, "BONE", "head"
    thing.location, thing.scale = (side * 0.1, 0, 0.6), (side, 1, 1.5)

head = rig.pose.bones["head"]
head.rotation_mode = "XYZ"
animate(head, "rotation_euler", [(1, (0, 0, 0)), (13, (0.4, 0.2, 0)), (25, (0, 0, 0))])
animate(smile, "value", [(1, 0), (10, 1), (25, 0)])
animate(frown, "value", [(1, 0.2), (18, 0.9), (25, 0.2)])
animate(blink, "value", [(1, 0), (7, 1), (12, 0), (25, 0.5)])


def points():
    bpy.context.view_layer.update()
    found = []
    for thing in [face, *eyes]:
        shown = thing.evaluated_get(bpy.context.evaluated_depsgraph_get())
        for point in shown.to_mesh().vertices:
            found.append([round(n, 5) for n in shown.matrix_world @ point.co])
        shown.to_mesh_clear()
    return found


at = {}
for frame in FRAMES:
    scene.frame_set(frame + 1)
    at[frame] = points()
# Shape keys without their animation show what they do at the first frame.
scene.frame_set(1)
expected = {"rest": points(), "animations": {"Scene": at}}
with open(f"{FOLDER}/face.json", "w") as file:
    json.dump(expected, file, separators=(",", ":"))
    file.write("\n")
bpy.ops.export_scene.gltf(
    filepath=f"{FOLDER}/face.glb",
    export_format="GLB",
    export_animation_mode="SCENE",
    export_anim_scene_split_object=False,
)
