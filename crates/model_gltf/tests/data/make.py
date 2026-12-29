# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes leg.glb and plant.glb with Blender, and beside each a .json file with
where Blender itself puts their points, in frames after the start of an animation.

    pip install bpy==5.3.1
    python make.py <folder>
"""

import json
import math
import sys

import bpy

FOLDER = sys.argv[1]
LAST = 25


def new_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps, scene.frame_start, scene.frame_end = 24, 1, LAST


def add(name, data):
    thing = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(thing)
    return thing


def mode(rig, name):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode=name)


def bone(rig, name, head, tail, parent=None, deform=True):
    new = rig.data.edit_bones.new(name)
    new.head, new.tail, new.use_deform = head, tail, deform
    if parent:
        new.parent, new.use_connect = rig.data.edit_bones[parent], True


def rings(name, sides, profile, color, smooth=True):
    """A shape around the vertical axis, from pairs of height and radius."""
    points, faces = [], []
    for i, (z, radius) in enumerate(profile):
        for k in range(sides):
            turn = math.tau * (k + 0.5) / sides
            points.append((radius * math.cos(turn), radius * math.sin(turn), z))
            if i:
                a, b = sides * (i - 1), sides * i
                n = (k + 1) % sides
                faces.append((a + k, a + n, b + n, b + k))
    faces.append(range(sides)[::-1])
    faces.append(range(len(points) - sides, len(points)))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(points, [], [list(face) for face in faces])
    mesh.polygons.foreach_set("use_smooth", [smooth] * len(mesh.polygons))
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    shader = material.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1)
    mesh.materials.append(material)
    return add(name, mesh)


def skin(thing, rig, weights):
    """`weights` says how much of each bone a height follows."""
    thing.parent = rig
    thing.modifiers.new("Armature", "ARMATURE").object = rig
    for point in thing.data.vertices:
        for name, weight in weights(point.co.z).items():
            group = thing.vertex_groups.get(name) or thing.vertex_groups.new(name=name)
            group.add([point.index], weight, "REPLACE")


def play(rig, action):
    rig.animation_data.action = action
    # What the action does not move keeps its place from the last one, but not in
    # the exported file.
    for posed in rig.pose.bones:
        posed.location, posed.scale = (0, 0, 0), (1, 1, 1)
        posed.rotation_mode, posed.rotation_quaternion = "QUATERNION", (1, 0, 0, 0)


def action(rig, name):
    rig.animation_data_create()
    new = bpy.data.actions.new(name)
    new.use_fake_user = True
    play(rig, new)


def save(name, rig, frames):
    scene = bpy.context.scene
    things = [thing for thing in scene.objects if thing.type == "MESH"]

    def points():
        bpy.context.view_layer.update()
        found = []
        for thing in things:
            shown = thing.evaluated_get(bpy.context.evaluated_depsgraph_get())
            for point in shown.to_mesh().vertices:
                found.append([round(n, 5) for n in shown.matrix_world @ point.co])
            shown.to_mesh_clear()
        return found

    rig.data.pose_position = "REST"
    expected = {"rest": points(), "animations": {}}
    rig.data.pose_position = "POSE"
    for made in bpy.data.actions:
        play(rig, made)
        expected["animations"][made.name] = at = {}
        for frame in frames:
            scene.frame_set(frame + 1)
            at[frame] = points()
    with open(f"{FOLDER}/{name}.json", "w") as file:
        json.dump(expected, file, separators=(",", ":"))
        file.write("\n")
    # What Blender's window for the export has unless it is changed, but for
    # `export_def_bones`: control bones are left out.
    bpy.ops.export_scene.gltf(
        filepath=f"{FOLDER}/{name}.glb", export_format="GLB", export_def_bones=True
    )


def leg():
    """Two bones that follow a control bone, which is not in the file."""
    new_scene()
    rig = add("Rig", bpy.data.armatures.new("Rig"))
    mode(rig, "EDIT")
    bone(rig, "thigh", (0, 0, 2), (0, -0.05, 1))
    bone(rig, "shin", (0, -0.05, 1), (0, 0, 0), "thigh")
    bone(rig, "control", (0, 0, 0), (0, 0.4, 0), deform=False)
    mode(rig, "OBJECT")
    follow = rig.pose.bones["shin"].constraints.new("IK")
    follow.target, follow.subtarget, follow.chain_count = rig, "control", 2
    shape = [(i / 4, 0.28) for i in range(9)]

    def weights(z):
        thigh = min(max((z - 0.7) / 0.6, 0), 1)
        return {"thigh": thigh, "shin": 1 - thigh}

    skin(rings("leg", 4, shape, (0.6, 0.4, 0.3), smooth=False), rig, weights)
    paths = {
        "walk": [(1, (0, -0.6, 0)), (13, (0, 0.6, 0.3)), (25, (0, -0.6, 0))],
        "crouch": [(1, (0, 0, 0)), (25, (0, 0.2, 0.9))],
    }
    for name, path in paths.items():
        action(rig, name)
        for frame, place in path:
            rig.pose.bones["control"].location = place
            rig.pose.bones["control"].keyframe_insert("location", frame=frame)
    save("leg", rig, [0, 6, 12, 19, 24])


def plant():
    """Every point of the stem follows up to four bones. The flower hangs on the
    last one, the pot on none, and the rig is moved, turned and scaled."""
    new_scene()
    rig = add("Rig", bpy.data.armatures.new("Rig"))
    mode(rig, "EDIT")
    low, high, count = 0.5, 3.0, 4
    size = (high - low) / count
    names = [f"stem.{i + 1}" for i in range(count)]
    for i, name in enumerate(names):
        ends = [(0, 0, low + size * n) for n in (i, i + 1)]
        bone(rig, name, *ends, names[i - 1] if i else None)
    mode(rig, "OBJECT")

    def weights(z):
        at = (z - low) / size - 0.5
        near = {name: 1.6 - abs(at - i) for i, name in enumerate(names)}
        near = {name: weight for name, weight in near.items() if weight > 0}
        return {name: weight / sum(near.values()) for name, weight in near.items()}

    shape = [(low - 0.1 + (high - low + 0.1) * i / 20, 0.11 - 0.002 * i) for i in range(21)]
    skin(rings("stem", 10, shape, (0.1, 0.4, 0.08)), rig, weights)
    pot = [(0, 0.3), (0.45, 0.42), (0.45, 0.48), (0.6, 0.48), (0.6, 0.4), (0.5, 0.38)]
    rings("pot", 16, pot, (0.55, 0.16, 0.06), smooth=False).parent = rig
    bud = [(0, 0.08), (0.08, 0.26), (0.24, 0.4), (0.36, 0.38), (0.3, 0.2), (0.34, 0.1)]
    flower = rings("flower", 12, bud, (0.8, 0.25, 0.02), smooth=False)
    flower.parent, flower.parent_type, flower.parent_bone = rig, "BONE", names[-1]
    # Blender counts from the tail of the bone, whose Y points along it.
    flower.rotation_euler.x = -math.pi / 2
    rig.location, rig.scale = (0.2, 0.1, 0), (0.5, 0.5, 0.5)
    rig.rotation_euler.z = 0.4

    action(rig, "sway")
    for frame, side in [(1, 0), (7, 1), (19, -1), (25, 0)]:
        for i, name in enumerate(names):
            posed = rig.pose.bones[name]
            turn = side * 0.17 * (i + 1)
            posed.rotation_quaternion = (math.cos(turn / 2), 0, 0, math.sin(turn / 2))
            posed.keyframe_insert("rotation_quaternion", frame=frame)
    action(rig, "grow")
    for frame, scale in [(1, 0.3), (25, 1)]:
        posed = rig.pose.bones[names[0]]
        posed.scale = (scale, scale, scale)
        posed.location = (0, 0, 0.1 - 0.1 * scale)
        posed.keyframe_insert("scale", frame=frame)
        posed.keyframe_insert("location", frame=frame)
    save("plant", rig, [0, 6, 15])


leg()
plant()
