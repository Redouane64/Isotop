# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes a round head with too many triangles, which a bone and a shape key move.

    blender --background --factory-startup --python make.py -- <file.blend> <action of the bone>...
"""

import sys

import bpy

file, *actions = sys.argv[sys.argv.index("--") + 1:]
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

armature = bpy.data.armatures.new("Rig")
rig = bpy.data.objects.new("Rig", armature)
scene.collection.objects.link(rig)
bpy.context.view_layer.objects.active = rig
bpy.ops.object.mode_set(mode="EDIT")
bone = armature.edit_bones.new("head")
bone.head, bone.tail = (0, 0, 0), (0, 0, 1)
bpy.ops.object.mode_set(mode="POSE")
rig.animation_data_create()
turned = rig.pose.bones["head"]
turned.rotation_mode = "XYZ"
for name in actions:
    action = bpy.data.actions.new(name)
    action.use_fake_user = True
    rig.animation_data.action = action
    for frame, angle in ((1, 0), (13, 0.5), (25, 0)):
        turned.rotation_euler.x = angle
        turned.keyframe_insert("rotation_euler", frame=frame)
bpy.ops.object.mode_set(mode="OBJECT")

bpy.ops.mesh.primitive_uv_sphere_add(segments=80, ring_count=60, radius=0.5, location=(0, 0, 1))
head = bpy.context.object
for polygon in head.data.polygons:
    polygon.use_smooth = True
head.parent = rig
head.vertex_groups.new(name="head").add(range(len(head.data.vertices)), 1, "REPLACE")
head.modifiers.new("Armature", "ARMATURE").object = rig
head.shape_key_add(name="Basis")
smile = head.shape_key_add(name="smile")
for point in smile.data:
    if point.co.y < -0.3:
        point.co.x *= 1.2
keys = head.data.shape_keys
keys.animation_data_create()
keys.animation_data.action = bpy.data.actions.new("face")
for frame, value in ((1, 0), (13, 1)):
    smile.value = value
    smile.keyframe_insert("value", frame=frame)

bpy.ops.wm.save_as_mainfile(filepath=file)
