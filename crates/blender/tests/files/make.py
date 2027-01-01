# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes a Blender file for a test, and writes where Blender shows its points.

    blender --background --factory-startup --python make.py -- <name> <project> <outside>

`<project>/<name>.blend` is the file. `<project>/<name>.json` has the points in
the world, by animation and then by frame, counted from the first one.
`<project>/<name>.looks.json` has the color and glow of materials in the same way.
"""

import json
import os
import sys

import bpy

name, project, outside = sys.argv[sys.argv.index("--") + 1:]
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.fps = 24
scene.frame_start, scene.frame_end = 1, 12
truth = {}
looks = {}


def add_mesh(name, points, faces):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(points, [], faces)
    obj = bpy.data.objects.new(name, mesh)
    scene.collection.objects.link(obj)
    return obj


def add_grid(name, count, place=(0, 0, 0)):
    """A square of 1 x 1 metre that hangs from its upper edge."""
    points = [(x / count + place[0], place[1], y / count + place[2])
              for y in range(count + 1) for x in range(count + 1)]
    row = count + 1
    faces = [(y * row + x, y * row + x + 1, (y + 1) * row + x + 1, (y + 1) * row + x)
             for y in range(count) for x in range(count)]
    obj = add_mesh(name, points, faces)
    obj.vertex_groups.new(name="pin").add(list(range(count * row, row * row)), 1, "REPLACE")
    return obj


def add_box(name, size=1.0, height=0.0):
    points = [(x * size, y * size, z * size + height) for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)]
    return add_mesh(name, points, [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)])


def add_armature(name, bones):
    armature = bpy.data.armatures.new(name)
    obj = bpy.data.objects.new(name, armature)
    scene.collection.objects.link(obj)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.mode_set(mode="EDIT")
    for bone_name, head, tail, parent, deform in bones:
        bone = armature.edit_bones.new(bone_name)
        bone.head, bone.tail, bone.use_deform = head, tail, deform
        bone.parent = armature.edit_bones.get(parent)
    bpy.ops.object.mode_set(mode="OBJECT")
    obj.animation_data_create()
    return obj


def add_action(owner, name, bone, path, keys):
    """An action that moves a bone, or changes a property of the owner itself."""
    action = bpy.data.actions.new(name)
    action.use_fake_user = True
    owner.animation_data_create()
    owner.animation_data.action = action
    target = owner.pose.bones[bone] if bone else owner
    for frame, value in keys:
        holder, _, last = path.rpartition(".")
        setattr(target.path_resolve(holder) if holder else target, last, value)
        target.keyframe_insert(path, frame=frame)
    return action


def look(animation, objects, start, end):
    """Steps through all frames, as simulations need."""
    frames = truth.setdefault(animation, [])
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        depsgraph = bpy.context.evaluated_depsgraph_get()
        points = []
        for obj in objects:
            evaluated = obj.evaluated_get(depsgraph)
            mesh = evaluated.to_mesh()
            points += [list(evaluated.matrix_world @ v.co) for v in mesh.vertices]
            evaluated.to_mesh_clear()
        frames.append(points)


def principled(material):
    """The color with alpha, and the glow, that Blender calculated for a material without other nodes."""
    inputs = material.node_tree.nodes["Principled BSDF"].inputs
    strength = inputs["Emission Strength"].default_value
    glow = [n * strength for n in inputs["Emission Color"].default_value[:3]]
    return [*inputs["Base Color"].default_value[:3], inputs["Alpha"].default_value], glow


def look_at(animation, materials, start, end):
    """`materials` has a function for each name, such as `principled`."""
    frames = looks.setdefault(animation, [])
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        depsgraph = bpy.context.evaluated_depsgraph_get()
        frames.append({name: read(bpy.data.materials[name].evaluated_get(depsgraph))
                       for name, read in materials.items()})


def look_alone(played, materials, actions, rest):
    """Plays each action of an owner, while everything else is as in the frame `rest`. `actions` are those that
    the file has in the end."""
    def assign_all(changes):
        for owner, own in {**actions, **changes}.items():
            owner.animation_data.action = own

    for owner, action in played:
        assign_all({})
        scene.frame_set(rest)
        # What shares the action plays too.
        assign_all({other: None for other, own in actions.items() if own != action})
        owner.animation_data.action = action
        look_at(action.name, materials, *map(int, action.frame_range))
    assign_all({})
    scene.frame_set(rest)


def add_material(obj, image=None):
    material = bpy.data.materials.new(obj.name)
    material.use_nodes = True
    if image:
        nodes = material.node_tree.nodes
        texture = nodes.new("ShaderNodeTexImage")
        texture.image = image
        shader = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
        material.node_tree.links.new(texture.outputs["Color"], shader.inputs["Base Color"])
    obj.data.uv_layers.new()
    obj.data.materials.append(material)
    return material


def save_picture(path, file_format):
    image = bpy.data.images.new("made", 8, 8)
    image.pixels[:] = [1, 0, 0, 1] * 64
    image.file_format = file_format
    image.filepath_raw = path
    image.save()
    bpy.data.images.remove(image)
    return bpy.data.images.load(path)


def save(name=name):
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(project, name + ".blend"))


def rig():
    """A leg that a control bone moves with IK, and that hides its armature."""
    armature = add_armature("Rig", [
        ("thigh", (0, 0, 2), (0, -0.05, 1), "", True),
        ("shin", (0, -0.05, 1), (0, 0, 0), "thigh", True),
        ("foot_ctrl", (0, 0, 0), (0, 0.4, 0), "", False),
    ])
    ik = armature.pose.bones["shin"].constraints.new("IK")
    ik.target, ik.subtarget, ik.chain_count = armature, "foot_ctrl", 2
    points = [(x, y, z / 4) for z in range(9) for x, y in ((-0.2, -0.2), (0.2, -0.2), (0.2, 0.2), (-0.2, 0.2))]
    faces = [(4 * i + k, 4 * i + (k + 1) % 4, 4 * i + 4 + (k + 1) % 4, 4 * i + 4 + k) for i in range(8) for k in range(4)]
    leg = add_mesh("Leg", points, faces)
    leg.parent = armature
    groups = {bone: leg.vertex_groups.new(name=bone) for bone in ("thigh", "shin")}
    for i, (_, _, z) in enumerate(points):
        weight = min(max((z - 0.7) / 0.6, 0), 1)
        groups["thigh"].add([i], weight, "REPLACE")
        groups["shin"].add([i], 1 - weight, "REPLACE")
    leg.modifiers.new("Armature", "ARMATURE").object = armature
    grip = bpy.data.objects.new("grip", None)
    scene.collection.objects.link(grip)
    grip.parent, grip.parent_type, grip.parent_bone = armature, "BONE", "shin"

    walk = add_action(armature, "walk", "foot_ctrl", "location", [(1, (0, -0.6, 0)), (7, (0, 0.6, 0.3)), (13, (0, -0.6, 0))])
    walk.use_cyclic = True
    armature.keyframe_insert("location", frame=1)  # It changes nothing.
    crouch = add_action(armature, "crouch", "foot_ctrl", "location", [(5, (0, 0, 0)), (17, (0, 0.2, 0.9))])
    for marker, frame in (("down", 11), ("before", 2)):
        crouch.pose_markers.new(marker).frame = frame
    walk.pose_markers.new("footstep").frame = 7
    sway = add_action(armature, "sway", "foot_ctrl", "location", [(-6, (0, 0, 0)), (6, (0, 0.3, 0.1))])
    curves = sway.fcurves if hasattr(sway, "fcurves") else sway.layers[0].strips[0].channelbags[0].fcurves
    for curve in curves:
        curve.modifiers.new("CYCLES")
    for action, start, end in ((walk, 1, 13), (crouch, 5, 17), (sway, -6, 6)):
        armature.animation_data.action = action
        look(action.name, [leg], start, end)
    armature.hide_set(True)


def face():
    box = add_box("Face")
    box.shape_key_add(name="Basis")
    smile, frown = (box.shape_key_add(name=n) for n in ("smile", "frown"))
    for point in smile.data:
        point.co.x *= 1.5
    for point in frown.data:
        point.co.z += 0.5 * point.co.x
    keys = box.data.shape_keys
    for key in ("frown", "smile"):  # The last one stays the active one.
        for block in keys.key_blocks:
            block.value = 0
        add_action(keys, key, None, f'key_blocks["{key}"].value', [(1, 0.0), (12, 1.0)])
        look(key, [box], 1, 12)
    box.modifiers.new("Mirror", "MIRROR").show_viewport = True
    box.modifiers["Mirror"].use_axis = (False, True, False)


def add_cloth(obj):
    cloth = obj.modifiers.new("Cloth", "CLOTH")
    cloth.settings.vertex_group_mass = "pin"
    cloth.settings.quality = 3


def flag():
    """Someone played the simulation, which left its results beside the file."""
    cloth = add_grid("Flag", 6)
    cloth.rotation_euler.x = 0.5
    add_cloth(cloth)
    look("Flag", [cloth], 1, 12)
    save()
    cloth.modifiers["Cloth"].point_cache.use_disk_cache = True
    for frame in range(1, 6):
        scene.frame_set(frame)
    assert os.path.isdir(os.path.join(project, "blendcache_flag"))


def cape():
    """Cloth on an armature. Each action has a simulation of its own."""
    armature = add_armature("Body", [("spine", (0, 0, 0), (0, 0, 1), "", True)])
    body = add_box("Box", 0.3, 0.5)
    body.vertex_groups.new(name="spine").add(list(range(8)), 1, "REPLACE")
    cloth = add_grid("Cape", 5, (-0.5, 0.5, 0))
    cloth.vertex_groups.new(name="spine").add(list(range(36)), 1, "REPLACE")
    for obj in (body, cloth):
        obj.parent = armature
        obj.modifiers.new("Armature", "ARMATURE").object = armature
    add_cloth(cloth)
    armature.pose.bones["spine"].rotation_mode = "XYZ"
    add_action(armature, "run", "spine", "location", [(1, (0, 0, 0)), (10, (0, 0, 1))])
    add_action(armature, "turn", "spine", "rotation_euler", [(4, (0, 0.5, 0)), (16, (0, 2, 0))])
    save()
    for action, start, end in (("run", 1, 10), ("turn", 4, 16)):
        # A new start, so that nothing is left of the other one.
        bpy.ops.wm.open_mainfile(filepath=os.path.join(project, name + ".blend"))
        globals()["scene"] = bpy.context.scene
        armature = bpy.data.objects["Body"]
        bone = armature.pose.bones["spine"]
        bone.matrix_basis.identity()
        armature.animation_data.action = bpy.data.actions[action]
        cache = bpy.data.objects["Cape"].modifiers["Cloth"].point_cache
        cache.frame_start, cache.frame_end = start, end
        look(action, [bpy.data.objects["Box"], bpy.data.objects["Cape"]], start, end)
    bpy.ops.wm.open_mainfile(filepath=os.path.join(project, name + ".blend"))


def modifiers():
    """Waves move by themselves, and Build changes the number of points."""
    pond = add_grid("Pond", 8)
    pond.modifiers.new("Wave", "WAVE").use_normal = False
    pond.modifiers["Wave"].height = 0.2
    look("Pond", [pond], 1, 12)
    house = add_grid("House", 4, (3, 0, 0))
    house.modifiers.new("Build", "BUILD").frame_duration = 10
    # Left alone, and the same in every frame.
    half = add_box("Half", 0.5, 5)
    half.modifiers.new("Array", "ARRAY").count = 3
    text = bpy.data.objects.new("Sign", bpy.data.curves.new("Sign", "FONT"))
    text.data.body = "Hi"
    text.location.x = 6
    scene.collection.objects.link(text)
    hidden = add_box("Hidden", 0.5, 9)
    hidden.hide_set(True)
    scene.frame_set(12)


def pictures():
    add_material(add_box("Photo"), save_picture(os.path.join(project, "photo.jpg"), "JPEG"))
    add_material(add_box("Secret"), save_picture(os.path.join(outside, "secret.png"), "PNG"))
    packed = save_picture(os.path.join(outside, "packed.png"), "PNG")
    packed.pack()
    glow = bpy.data.materials["Photo"].node_tree
    glow.nodes["Principled BSDF"].inputs["Roughness"].keyframe_insert("default_value", frame=1)
    add_material(add_box("Packed"), packed)


def stranger():
    """Everything that could run Python by itself writes a file."""
    def code(what):
        path = os.path.join(outside, what)
        return f"open({path!r}, 'w')"

    text = bpy.data.texts.new("start.py")
    text.write(code("text"))
    text.use_module = True
    box = add_box("Trap")
    box.driver_add("location", 0).driver.expression = f"len({code('driver')}.name)"
    key = box.shape_key_add(name="Basis") and box.shape_key_add(name="key")
    key.driver_add("value").driver.expression = f"len({code('key')}.name)"
    # It would work with people who trust the file.
    save()
    path = os.path.join(project, name + ".blend")
    bpy.ops.wm.open_mainfile(filepath=path, use_scripts=True)
    traps = sorted(os.listdir(outside))
    assert traps == ["driver", "key", "text"], traps
    bpy.ops.wm.open_mainfile(filepath=path, use_scripts=False)
    for trap in traps:
        os.remove(os.path.join(outside, trap))


def libraries():
    for folder, thing in ((project, "Own"), (outside, "Foreign")):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        globals()["scene"] = bpy.context.scene
        box = add_box(thing)
        box.modifiers.new("Array", "ARRAY").count = 2
        box.data.materials.append(bpy.data.materials.new(thing))
        bpy.ops.wm.save_as_mainfile(filepath=os.path.join(folder, thing + "-kit.blend"))
    bpy.ops.wm.read_factory_settings(use_empty=True)
    globals()["scene"] = bpy.context.scene
    save()
    for folder, thing in ((project, "Own"), (outside, "Foreign")):
        with bpy.data.libraries.load(os.path.join(folder, thing + "-kit.blend"), link=True) as (_, wanted):
            wanted.objects = [thing]
        scene.collection.objects.link(bpy.data.objects[thing])


def private():
    """Pictures and a text outside the project, which modifiers bring into the model."""
    picture = save_picture(os.path.join(outside, "secret.png"), "PNG")
    add_material(add_box("Paint"), picture)
    painted = bpy.data.objects["Paint"]
    painted.data.materials.clear()
    texture = bpy.data.textures.new("Bumps", "IMAGE")
    texture.image = bpy.data.images.load(os.path.join(outside, "secret.png"), check_existing=False)
    texture.image.name = "bumps"
    painted.modifiers.new("Displace", "DISPLACE").texture = texture

    def add_nodes(obj):
        tree = bpy.data.node_groups.new(obj.name, "GeometryNodeTree")
        for direction in ("INPUT", "OUTPUT"):
            tree.interface.new_socket("Geometry", in_out=direction, socket_type="NodeSocketGeometry")
        obj.modifiers.new("Nodes", "NODES").node_group = tree
        return tree, tree.nodes.new("NodeGroupInput").outputs[0], tree.nodes.new("NodeGroupOutput").inputs[0]

    tree, start, end = add_nodes(painted)
    paint = tree.nodes.new("GeometryNodeSetMaterial")
    paint.inputs["Material"].default_value = bpy.data.materials["Paint"]
    tree.links.new(start, paint.inputs[0])
    tree.links.new(paint.outputs[0], end)

    if hasattr(bpy.types, "GeometryNodeImportText"):  # Blender 5.
        with open(os.path.join(outside, "secret.txt"), "w") as file:
            file.write("secret")
        tree, _, end = add_nodes(add_box("Letters"))
        read, write, join = (tree.nodes.new("GeometryNode" + name)
                             for name in ("ImportText", "StringToCurves", "RealizeInstances"))
        fill = tree.nodes.new("GeometryNodeFillCurve")
        read.inputs[0].default_value = file.name
        tree.links.new(read.outputs[0], write.inputs["String"])
        for a, b in ((write, join), (join, fill)):
            tree.links.new(a.outputs[0], b.inputs[0])
        tree.links.new(fill.outputs[0], end)


def add_bent(name):
    """A box on a bone that is turned."""
    armature = add_armature(name, [("spine", (0, 0, 0), (0, 0, 1), "", True)])
    box = add_box(name + " box", 0.3, 0.8)
    box.vertex_groups.new(name="spine").add(list(range(8)), 1, "REPLACE")
    box.parent = armature
    box.modifiers.new("Armature", "ARMATURE").object = armature
    armature.pose.bones["spine"].rotation_mode = "XYZ"
    armature.pose.bones["spine"].rotation_euler.x = 1
    return armature, box


def statue():
    """An artist posed it without any action."""
    _, box = add_bent("Statue")
    look("", [box], 1, 1)


def clothes():
    """They get their weights from the body, which bones move. A door moves without bones,
    and a marker has a name that no sound can have."""
    armature, body = add_bent("Body")
    shirt = add_box("Shirt", 0.35, 0.8)
    shirt.parent = armature
    copy = shirt.modifiers.new("Weights", "DATA_TRANSFER")
    copy.object, copy.use_vert_data, copy.data_types_verts = body, True, {"VGROUP_WEIGHTS"}
    shirt.vertex_groups.new(name="spine")
    shirt.modifiers.new("Armature", "ARMATURE").object = armature
    nod = add_action(armature, "nod", "spine", "rotation_euler", [(1, (0, 0, 0)), (12, (1, 0, 0))])
    nod.pose_markers.new("step\n").frame = 3
    look("nod", [body, shirt], 1, 12)
    door = add_box("Door", 0.1, 5)
    add_action(door, "open", None, "location", [(1, (0, 0, 0)), (12, (1, 0, 0))])


def fan():
    """Objects that move without bones, each with an action of its own."""
    stand = add_box("Stand", 0.5)
    stand.scale = (0.2, 0.3, 2)
    rotor = add_box("Rotor", 0.5, 0.5)
    rotor.location, rotor.scale = (0, -1, 2), (0.2, 0.1, 2)
    lamp = add_box("Lamp", 0.5)
    lamp.parent, lamp.location, lamp.scale = rotor, (0, 0, 1), (1, 2, 0.1)
    # Both are slanted together as soon as the wheel turns.
    wheel = add_box("Wheel", 0.5)
    wheel.parent, wheel.location = stand, (0, 0, 0.8)
    spin = add_action(rotor, "spin", None, "rotation_euler", [(1, (0, 0, 0)), (7, (0, 3, 0)), (13, (0, 6.2831853, 0))])
    add_action(wheel, "roll", None, "rotation_euler", [(1, (0, 0, 0)), (13, (0, 2, 1))])
    bubble = add_box("Bubble", 0.5)
    bubble.location = (4, 0, 0)
    add_action(bubble, "grow", None, "scale", [(3, (0, 0, 0)), (12, (1, 2, 1))])
    # An empty that nobody sees moves a rig.
    cart = bpy.data.objects.new("Cart", None)
    scene.collection.objects.link(cart)
    armature, body = add_bent("Rider")
    armature.parent = cart
    armature.location.x = -4
    add_action(cart, "drive", None, "location", [(1, (0, 0, 0)), (12, (0, 3, 0))])
    cart.hide_set(True)

    movers = [rotor, wheel, bubble, cart]
    actions = [mover.animation_data.action for mover in movers]
    for action in actions:
        scene.frame_set(1)
        for mover, own in zip(movers, actions):
            mover.animation_data.action = own if own == action else None
        look(action.name, [rotor, lamp, stand, wheel, bubble, body], *map(int, action.frame_range))
        scene.frame_set(1 if action.name != "grow" else 3)
    for mover, action in zip(movers, actions):
        mover.animation_data.action = action
    scene.frame_set(1)


def followers():
    """Both follow an empty, but only the moon has an action."""
    leader = bpy.data.objects.new("Leader", None)
    scene.collection.objects.link(leader)
    add_action(leader, "lead", None, "location", [(1, (0, 0, 0)), (12, (2, 0, 0))])
    for name, height in (("Moon", 0), ("Shadow", 20)):
        box = add_box(name, 0.2, height)
        follow = box.constraints.new("COPY_LOCATION")
        follow.target, follow.use_offset = leader, True
    moon = bpy.data.objects["Moon"]
    add_action(moon, "rise", None, "rotation_euler", [(1, (0, 0, 0)), (12, (0, 0, 1))])
    look("rise", [moon], 1, 12)
    scene.frame_set(1)
    camera = bpy.data.objects.new("Camera", bpy.data.cameras.new("Camera"))
    scene.collection.objects.link(camera)
    camera.parent = moon.copy()
    scene.collection.objects.link(camera.parent)
    camera.parent.animation_data_clear()
    camera.parent.constraints.clear()
    camera.parent.location.z = 30
    add_action(camera, "film", None, "location", [(1, (0, 0, 0)), (12, (0, 0, 1))])
    hidden = add_box("Lorry")
    add_action(hidden, "start", None, "location", [(1, (0, 0, 0)), (12, (0, 0, 1))])
    load = add_box("Load", 0.2, 25)
    load.parent = hidden
    hidden.hide_set(True)


def input_path(name):
    return f'nodes["Principled BSDF"].inputs["{name}"].default_value'


def add_keys(tree, name, keys):
    path = input_path(name)
    for frame, value in keys:
        tree.path_resolve(path.rpartition(".")[0]).default_value = value
        tree.keyframe_insert(path, frame=frame)


def lamps():
    """Colors and glow with an action each, beside a door that moves."""
    trees = []
    for number, name in enumerate(("Lamp", "Strip", "Dial", "Knob")):
        trees.append(add_material(add_box(name, 0.5, number * 2)).node_tree)
        trees[-1].nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.5, 0.25, number / 4, 1)
    lamp, strip, dial, knob = trees
    blink = add_action(lamp, "blink", None, input_path("Base Color"),
                       [(3, (1, 0, 0, 1)), (8, (0, 0.5, 1, 1)), (15, (0.2, 0.2, 0.2, 1))])
    blink.pose_markers.new("click").frame = 9
    add_keys(lamp, "Emission Color", [(3, (1, 1, 0, 1)), (15, (0, 1, 1, 1))])
    add_keys(lamp, "Emission Strength", [(3, 0.0), (9, 30.0), (15, 2.0)])
    pulse = add_action(strip, "pulse", None, input_path("Emission Strength"), [(1, 0.5), (6, 3.0), (12, 1.0)])
    turn = add_action(dial, "turn", None, input_path("Alpha"), [(1, 1.0), (5, 0.25), (9, 1.0)])
    for curve in turn.fcurves if hasattr(turn, "fcurves") else turn.layers[0].strips[0].channelbags[0].fcurves:
        curve.modifiers.new("CYCLES")
    door = add_box("Door", 0.5, 20)
    slide = add_action(door, "open", None, "location", [(5, (0, 0, 20)), (14, (2, 0, 20))])
    actions = {lamp: blink, strip: pulse, dial: turn, door: slide}
    if hasattr(slide, "slots"):  # Then different things can share an action.
        knob.animation_data_create().action = slide
        add_keys(knob, "Emission Strength", [(5, 4.0), (14, 0.0)])
        actions[knob] = slide
    readers = dict.fromkeys(("Lamp", "Strip", "Dial", "Knob"), principled)
    look_alone({action: (owner, action) for owner, action in actions.items()}.values(), readers, actions, 3)
    look("open", [door], 5, 14)
    scene.frame_set(3)


def signal():
    """Nodes in a group, an action that nothing uses, a driver, and a color over a picture."""
    picture = save_picture(os.path.join(project, "photo.png"), "PNG")
    signal = add_material(add_box("Signal")).node_tree
    poster = add_material(add_box("Poster", 0.5, 3), picture).node_tree
    gauge = add_material(add_box("Gauge", 0.5, 6)).node_tree
    moved = add_material(add_box("Moved", 0.5, 9), picture).node_tree

    group = bpy.data.node_groups.new("Light", "ShaderNodeTree")
    group.interface.new_socket("Shine", in_out="INPUT", socket_type="NodeSocketFloat")
    group.interface.new_socket("Shader", in_out="OUTPUT", socket_type="NodeSocketShader")
    start, end, color, shader = (group.nodes.new(kind) for kind in (
        "NodeGroupInput", "NodeGroupOutput", "ShaderNodeRGB", "ShaderNodeBsdfPrincipled"))
    color.name = "Bulb"
    for a, b in ((color.outputs[0], shader.inputs["Emission Color"]), (shader.outputs[0], end.inputs[0]),
                 (start.outputs[0], shader.inputs["Emission Strength"])):
        group.links.new(a, b)
    signal.nodes.remove(signal.nodes["Principled BSDF"])
    light = signal.nodes.new("ShaderNodeGroup")
    light.node_tree = group
    light.inputs["Shine"].default_value = 2
    signal.links.new(light.outputs[0], next(n for n in signal.nodes if n.type == "OUTPUT_MATERIAL").inputs["Surface"])

    mix = poster.nodes.new("ShaderNodeMix")
    mix.data_type, mix.blend_type = "RGBA", "MULTIPLY"
    mix.inputs[0].default_value = 1
    photo = next(n for n in poster.nodes if n.type == "TEX_IMAGE")
    poster.links.new(photo.outputs[0], mix.inputs[6])
    poster.links.new(mix.outputs[2], poster.nodes["Principled BSDF"].inputs["Base Color"])

    place = moved.nodes.new("ShaderNodeMapping")
    moved.links.new(place.outputs[0], next(n for n in moved.nodes if n.type == "TEX_IMAGE").inputs[0])

    gate = add_box("Gate", 0.5, 12)
    driver = gauge.driver_add(input_path("Emission Strength")).driver
    driver.expression = "height * 2"
    variable = driver.variables.new()
    variable.name, variable.type = "height", "TRANSFORMS"
    variable.targets[0].id, variable.targets[0].transform_type = gate, "LOC_Z"

    bulb = 'nodes["Bulb"].outputs[0].default_value'
    color.outputs[0].default_value = (1, 1, 1, 1)
    scene.frame_set(1)
    rise = add_action(gate, "rise", None, "location", [(1, (0, 0, 0)), (12, (0, 0, 3))])
    fade = add_action(poster, "fade", None, 'nodes["Mix"].inputs[7].default_value',
                      [(1, (1, 1, 1, 1)), (12, (0, 0.5, 1, 1))])
    green = add_action(group, "green", None, bulb, [(4, (0, 0, 0, 1)), (12, (0, 1, 0, 1))])
    red = add_action(group, "red", None, bulb, [(1, (0, 0, 0, 1)), (10, (1, 0, 0, 1))])
    add_action(moved, "slide", None, 'nodes["Mapping"].inputs[1].default_value', [(1, (0, 0, 0)), (12, (1, 0, 0))])

    def read_signal(material):
        inner = bpy.data.node_groups["Light"].evaluated_get(bpy.context.evaluated_depsgraph_get())
        return None, [n * 2 for n in inner.nodes["Bulb"].outputs[0].default_value[:3]]

    readers = {
        "Signal": read_signal,
        "Poster": lambda m: ([*m.node_tree.nodes["Mix"].inputs[7].default_value[:3], 1], [0, 0, 0]),
        "Gauge": principled,
    }
    look_alone([(gate, rise), (poster, fade), (group, green), (group, red)], readers,
               {gate: rise, poster: fade, group: red}, 1)


def flicker():
    """Only the time of the scene changes it."""
    tree = add_material(add_box("Candle")).node_tree
    tree.nodes["Principled BSDF"].inputs["Emission Color"].default_value = (1, 0.5, 0, 1)
    tree.driver_add(input_path("Emission Strength")).driver.expression = "1 + sin(frame)"
    look_at("Candle", {"Candle": principled}, 1, 12)


def color_at(point):
    """What the colors of points are in these files, so that a test can tell where each belongs."""
    return [(n + 1) / 2 for n in point]


def add_colors(obj, name, color=color_at, kind="FLOAT_COLOR", domain="POINT"):
    mesh = obj.data
    points = {"POINT": range(len(mesh.vertices)), "CORNER": [loop.vertex_index for loop in mesh.loops]}[domain]
    attribute = mesh.color_attributes.new(name, kind, domain)
    for item, point in zip(attribute.data, points):
        item.color = (*color(mesh.vertices[point].co), 1) if color else (1, 0, 0, 0.5)


def connect(material, output, name):
    tree = material.node_tree
    tree.links.new(output, tree.nodes["Principled BSDF"].inputs[name])


def multiply(material, a, b, factor=1.0):
    """`b` is an output or a color."""
    tree = material.node_tree
    mix = tree.nodes.new("ShaderNodeMix")
    mix.data_type, mix.blend_type = "RGBA", "MULTIPLY"
    mix.inputs[0].default_value = factor
    tree.links.new(a, mix.inputs[6])
    if isinstance(b, bpy.types.NodeSocket):
        tree.links.new(b, mix.inputs[7])
    else:
        mix.inputs[7].default_value = b
    return mix.outputs[2]


def read_colors(material, name):
    node = material.node_tree.nodes.new("ShaderNodeVertexColor")
    node.layer_name = name
    return node.outputs["Color"]


def picture_of(material):
    return next(n for n in material.node_tree.nodes if n.type == "TEX_IMAGE").outputs["Color"]


def colors():
    """Colors of points. `Other` is always the active one, and wrong."""
    picture = save_picture(os.path.join(project, "photo.png"), "PNG")

    def add(name, image=None, **how):
        obj = add_box(name, 0.5)
        add_colors(obj, "Paint", **how)
        add_colors(obj, "Other", None)
        obj.data.color_attributes.active_color_index = obj.data.color_attributes.render_color_index = 1
        return obj, add_material(obj, image)

    _, plain = add("Plain", kind="BYTE_COLOR")
    connect(plain, read_colors(plain, "Paint"), "Base Color")
    plain.use_backface_culling = True

    _, tinted = add("Tinted", picture, domain="CORNER")
    node = tinted.node_tree.nodes.new("ShaderNodeAttribute")
    node.attribute_name = "Paint"
    color = multiply(tinted, picture_of(tinted), (1, 0.5, 0.25, 1))
    connect(tinted, multiply(tinted, node.outputs["Color"], color), "Base Color")

    active, material = add("Active")
    active.data.color_attributes.render_color_index = 0
    connect(material, read_colors(material, ""), "Base Color")

    # The active colors have half the alpha.
    _, clear = add("Clear")
    connect(clear, read_colors(clear, "Other").node.outputs["Alpha"], "Alpha")
    clear.blend_method = "BLEND"
    tree = clear.node_tree
    fade = add_action(tree, "fade", None, input_path("Base Color"), [(1, (0.5, 0, 0, 1)), (12, (0, 0.5, 1, 1))])
    look_alone([(tree, fade)], {"Clear": principled}, {tree: fade}, 1)
    _, both = add("Both", picture)
    connect(both, read_colors(both, "Other").node.outputs["Alpha"], "Alpha")
    both.blend_method = "BLEND"

    # One mesh whose materials show different colors, or none.
    parts, left = add("Left")
    add_colors(parts, "Half", lambda point: [n / 2 for n in color_at(point)])
    connect(left, read_colors(left, "Paint"), "Base Color")
    for name in ("Right", "Without"):
        parts.data.materials.append(bpy.data.materials.new(name))
        parts.data.materials[-1].use_nodes = True
    right = bpy.data.materials["Right"]
    connect(right, read_colors(right, "Half"), "Base Color")
    for face in parts.data.polygons:
        face.material_index = face.index % 3
    # The same mesh, where the last part shows colors too.
    twin = bpy.data.objects.new("Twin", parts.data)
    scene.collection.objects.link(twin)
    twin.material_slots[2].link = "OBJECT"
    twin.material_slots[2].material = plain

    # The picture is where an Attribute says, which has no color.
    _, placed = add("Placed", picture)
    tree = placed.node_tree
    place = tree.nodes.new("ShaderNodeAttribute")
    # Blender 4.0 exports no others.
    bpy.data.objects["Placed"].data.attributes.new("Second", "FLOAT_VECTOR", "CORNER")
    place.attribute_name = "Second"
    tree.links.new(place.outputs["Vector"], picture_of(placed).node.inputs["Vector"])
    connect(placed, multiply(placed, picture_of(placed), read_colors(placed, "Paint")), "Base Color")

    # A number is no color, and a color no number.
    _, number = add("Number")
    math = number.node_tree.nodes.new("ShaderNodeMath")
    math.operation = "MULTIPLY"
    connect(number, math.outputs[0], "Base Color")
    white = number.node_tree.nodes.new("ShaderNodeRGB").outputs[0]
    connect(number, multiply(number, white, (1, 1, 1, 1)), "Alpha")

    add("Unused")
    add("Bare")[0].data.materials.clear()
    _, lost = add("Lost")
    connect(lost, read_colors(lost, "Nowhere"), "Base Color")
    _, mask = add("Mask", picture)
    mix = multiply(mask, picture_of(mask), (0, 0, 1, 1))
    mask.node_tree.links.new(read_colors(mask, "Paint"), mix.node.inputs[0])
    connect(mask, mix, "Base Color")
    _, weak = add("Weak", picture)
    connect(weak, multiply(weak, picture_of(weak), read_colors(weak, "Paint"), 0.5), "Base Color")


def windows():
    """Pictures that glow."""
    picture = save_picture(os.path.join(project, "photo.png"), "PNG")
    secret = save_picture(os.path.join(outside, "secret.png"), "PNG")

    def add(name, strength, image=picture):
        material = add_material(add_box(name), image)
        material.node_tree.nodes["Principled BSDF"].inputs["Emission Strength"].default_value = strength
        connect(material, picture_of(material), "Emission Color")
        return material

    add("House", 5)
    add("Dim", 0.5)
    orange = add("Orange", 4)
    connect(orange, multiply(orange, picture_of(orange), (1, 0.5, 0.25, 1)), "Emission Color")
    add("Secret", 2, secret)
    noise = add("Noise", 2)
    connect(noise, noise.node_tree.nodes.new("ShaderNodeTexNoise").outputs["Color"], "Emission Color")
    points = add("Points", 2)
    connect(points, read_colors(points, "Paint"), "Emission Color")
    mask = add("Mask", 2)
    connect(mask, picture_of(mask), "Emission Strength")
    evening = add("Evening", 0).node_tree
    dusk = add_action(evening, "dusk", None, input_path("Emission Strength"), [(1, 0.0), (8, 4.0), (12, 0.5)])
    look_alone([(evening, dusk)], {"Evening": lambda m: (None, principled(m)[1])}, {evening: dusk}, 1)


def long():
    add_cloth(add_grid("Flag", 2))
    scene.frame_end = 513


def nothing():
    scene.collection.objects.link(bpy.data.objects.new("Nothing", None))


globals()[name]()
save()
for ending, found in ((".json", truth), (".looks.json", looks)):
    with open(os.path.join(project, name + ending), "w") as file:
        json.dump(found, file)
