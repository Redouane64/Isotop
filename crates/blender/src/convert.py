# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Runs inside Blender, and writes a .blend file as glTF Binary.

    blender --background --factory-startup --disable-autoexec --python convert.py \
        -- file.blend project-folder result-folder

It writes `model.glb` and `report.json`. It must work in Blender 4.0 and later.
"""

import json
import os
import struct
import sys
import traceback

import bpy

try:
    import numpy as np
except ImportError:  # Ubuntu's Blender comes without it.
    np = None

FLOAT = 5126
# What can be a mesh, and what is left out without a word.
SHAPES = {"MESH", "CURVE", "SURFACE", "META", "FONT"}
SILENT = {"ARMATURE", "EMPTY", "CAMERA", "LIGHT", "LIGHT_PROBE", "SPEAKER", "LATTICE"}
# Modifiers whose result changes by itself over time.
TIMED = {"BUILD", "CLOTH", "DYNAMIC_PAINT", "EXPLODE", "MESH_CACHE", "MESH_SEQUENCE_CACHE", "OCEAN",
         "SOFT_BODY", "WAVE"}
# The same for nodes of Geometry Nodes.
TIMED_NODES = {"GeometryNodeInputSceneTime", "GeometryNodeSimulationInput"}
# Modifiers that only look where another object is, not at its shape.
PLACE_ONLY = {"ARRAY", "BEVEL", "CAST", "DISPLACE", "MIRROR", "NORMAL_EDIT", "SCREW", "SIMPLE_DEFORM",
              "UV_PROJECT", "UV_WARP", "WARP"}

warnings = []


class Stop(Exception):
    """The file can't be converted."""

    def __init__(self, message, fix):
        super().__init__(message)
        self.message = message
        self.fix = fix


def warn(text):
    if text not in warnings:
        warnings.append(text)


# ---- Opening the file ----


def open_file(path):
    try:
        bpy.ops.wm.open_mainfile(filepath=path, use_scripts=False)
    except RuntimeError as error:
        raise Stop(
            f"Blender {bpy.app.version_string} can't open the file. It is damaged, or from a newer Blender",
            "open it in the Blender that made it and save it again, or install the newest Blender",
        ) from error
    if bpy.data.version[:2] > bpy.app.version[:2]:
        newer = ".".join(map(str, bpy.data.version[:2]))
        warn(f"The file was saved with Blender {newer}, but converted with the older "
             f"{bpy.app.version_string}, so some things can be missing: install the newer one")


def is_inside(path, project):
    # Looking at a path on another computer would already tell that computer who
    # is there, so its name has to be enough.
    if not os.path.normcase(path).startswith(os.path.normcase(os.path.splitdrive(project)[0])):
        return False
    path, project = (os.path.normcase(os.path.realpath(p)) for p in (path, project))
    try:
        return os.path.commonpath([path, project]) == project
    except ValueError:  # Another drive of Windows.
        return False


def full_path(item):
    return bpy.path.abspath(item.filepath, library=item.library)


def remove_outside(project):
    """Forgets libraries and recorded shapes that are not in the project."""
    paths = [(item, full_path(item)) for group in (bpy.data.libraries, bpy.data.cache_files) for item in group]
    # Some modifiers of Blender are in files of its own.
    own = bpy.utils.system_resource("DATAFILES")
    paths = [(item, path) for item, path in paths if not is_inside(path, own)]
    outside = [(item, path) for item, path in paths if not is_inside(path, project)]
    for item, path in paths:
        if (item, path) not in outside and not os.path.exists(path):
            warn(f"“{file_name(path)}”, which the file uses, is missing: put it back into the project")
    # Removing one library can remove others that it uses.
    for name, group, path in [(i.name, i.bl_rna.identifier, path) for i, path in outside]:
        warn(f"“{file_name(path)}” is outside the project, so nothing from it is in the model: "
             "put it into the project, or append its contents instead of linking them")
        group = bpy.data.libraries if group == "Library" else bpy.data.cache_files
        item = group.get(name)
        if item:
            group.remove(item)


def file_name(path):
    """Also of a path from another system."""
    return path.replace("\\", "/").rstrip("/").split("/")[-1]


def make_all_local():
    """Linked objects can't be changed."""
    if bpy.data.libraries:
        bpy.ops.object.make_local(type="ALL")
    for obj in bpy.data.objects:
        if obj.override_library:
            obj.make_local(clear_liboverride=True)


# ---- What is shown ----


def shown_objects():
    """Those that people see, and those that they see through instances of collections."""
    layer = bpy.context.view_layer
    shown = [obj for obj in layer.objects if obj.visible_get()]
    for obj in shown:  # It grows meanwhile.
        if obj.instance_type == "COLLECTION" and obj.instance_collection:
            shown.extend(o for o in obj.instance_collection.all_objects if o not in shown)
    return shown


def show_armatures(shown):
    """Artists often hide the armature that moves what they show."""
    layer = bpy.context.view_layer
    for obj in list(shown):
        needed = [m.object for m in obj.modifiers if m.type == "ARMATURE"]
        needed.append(obj.parent)
        for armature in needed:
            if armature is None or armature.type != "ARMATURE" or armature in shown:
                continue
            armature.hide_viewport = False
            if armature.name not in bpy.context.scene.collection.objects:
                bpy.context.scene.collection.objects.link(armature)
            layer.update()
            armature.hide_set(False)
            shown.append(armature)


def check_objects(shown):
    """Leaves out what can't be converted."""
    for obj in list(shown):
        problem = None
        if any(m.type == "FLUID" and m.fluid_type == "DOMAIN" for m in obj.modifiers):
            problem = "is a fluid or smoke, which can't be recorded: use particles of the engine instead"
        elif obj.type not in SHAPES | SILENT:
            problem = f"is of the type {type_name(obj)}, which can't be converted: convert it to a mesh"
        if problem:
            warn(f"“{obj.name}” {problem}. It is left out")
            shown.remove(obj)
            bpy.data.objects.remove(obj)
            continue
        if obj.rigid_body and obj.rigid_body.type == "ACTIVE" and not obj.rigid_body.kinematic:
            warn(f"“{obj.name}” is moved by rigid body physics, which is left out: "
                 "use Object > Rigid Body > Bake to Keyframes")
        if len(obj.particle_systems):
            warn(f"The particles and hair of “{obj.name}” are left out: convert them to a mesh")
    parents = {i.parent.original for i in bpy.context.evaluated_depsgraph_get().object_instances if i.is_instance}
    for obj in shown:
        if obj in parents and obj.type == "MESH" and not len(obj.particle_systems):
            warn(f"“{obj.name}” shows copies of other objects, which are left out: use the node Realize "
                 "Instances, or Object > Apply > Make Instances Real")


def type_name(obj):
    return obj.bl_rna.properties["type"].enum_items[obj.type].name


def check_drivers(shown):
    """Blender runs Python in drivers only for files that people trust."""
    for obj in shown:
        keys = getattr(obj.data, "shape_keys", None)
        for owner in filter(None, (obj, obj.data, keys)):
            data = owner.animation_data
            for curve in data.drivers if data else ():
                if curve.driver.type == "SCRIPTED" and not curve.driver.is_simple_expression:
                    warn(f"“{obj.name}” has a driver with Python, which is never run, so its value doesn't "
                         "change: use a simple expression, or bake it into an action")


# ---- Actions ----


def kind_of(owner):
    """As actions call it."""
    for kind in (bpy.types.NodeTree, bpy.types.Curve):  # These have kinds of their own.
        if isinstance(owner, kind):
            return kind.__name__.upper()
    return owner.bl_rna.identifier.upper()


def slot_for(owner, action):
    """The part of an action for something. None before Blender 4.4, which had no slots."""
    slots = [s for s in getattr(action, "slots", ()) if s.target_id_type in (kind_of(owner), "UNSPECIFIED")]
    named = [s for s in slots if s.identifier[2:] == owner.name]
    return (named or slots or [None])[0]


def curves_for(owner, action, slot=None):
    if not hasattr(action, "slots"):
        return list(action.fcurves) if action.id_root == kind_of(owner) else []
    slot = slot or slot_for(owner, action)
    if slot is None:
        return []
    bags = [strip.channelbag(slot) for layer in action.layers for strip in layer.strips]
    return [curve for bag in bags if bag for curve in bag.fcurves]


def assign(owner, action):
    data = owner.animation_data
    data.action = action
    if hasattr(data, "action_slot") and data.action_slot is None:
        data.action_slot = slot_for(owner, action)


def fits(owner, action):
    """Whether an action that nothing uses was made for this."""
    curves = curves_for(owner, action)
    if kind_of(owner) == "OBJECT":
        curves = [c for c in curves if c.data_path.startswith("pose.bones[")]
        if not curves:  # Any object could move like this, so only the name can tell.
            slot = slot_for(owner, action)
            return slot is not None and slot.identifier[2:] == owner.name
    return any(resolves(owner, curve.data_path) for curve in curves)


def resolves(owner, path):
    try:
        owner.path_resolve(path)
        return True
    except ValueError:
        return False


def prepare_actions(shown):
    """Gives every action to what it moves, in a form that Blender exports under
    the name of the action. Returns the actions of each owner."""
    unused = [a for a in bpy.data.actions if a.users == int(a.use_fake_user)]
    found = {}
    for obj in shown:
        for owner in filter(None, (obj, getattr(obj.data, "shape_keys", None))):
            own = []
            data = owner.animation_data
            if data:
                if data.use_tweak_mode:
                    data.use_tweak_mode = False
                strips = [strip for track in data.nla_tracks for strip in track.strips]
                own = [a for a in [data.action, *(strip.action for strip in strips)] if a]
            own = list(dict.fromkeys([*own, *(a for a in unused if fits(owner, a))]))
            if not own:
                continue
            data = data or owner.animation_data_create()
            for track in list(data.nla_tracks):
                data.nla_tracks.remove(track)
            data.use_nla = False
            for action in own:
                if action != data.action:
                    track = data.nla_tracks.new()
                    track.name = action.name
                    strip = track.strips.new(action.name, int(action.frame_range[0]), action)
                    if hasattr(strip, "action_slot") and strip.action_slot is None:
                        strip.action_slot = slot_for(owner, action)
            found[owner] = own
    given = {action for own in found.values() for action in own}
    for action in unused:
        if action not in given:
            warn(f"The action “{action.name}” is left out, because nothing that is shown uses it: "
                 "assign it to its object, or delete it")
    return found


def frames_of(action):
    """The same as the exporter's."""
    start, end = action.frame_range
    return int(start), int(end)


def action_extras(action, owners):
    curves = [c for owner in owners for c in curves_for(owner, action)]
    moving = [c for c in curves if len(c.keyframe_points) > 1]
    cycles = [any(m.type == "CYCLES" and not m.mute for m in c.modifiers) for c in moving]
    start, end = frames_of(action)
    events = []
    for marker in sorted(action.pose_markers, key=lambda m: m.frame):
        if start <= marker.frame <= end:
            events.append({"at": (marker.frame - start) / frame_rate(), "name": marker.name})
        else:
            warn(f"The marker “{marker.name}” is left out, because it is before the start or after the end "
                 f"of the action “{action.name}”: move it")
    return {"repeats": action.use_cyclic or (bool(cycles) and all(cycles)), "events": events}


def frame_rate():
    render = bpy.context.scene.render
    return render.fps / render.fps_base


# ---- Motion that has to be recorded ----


def references(item):
    """The objects that a modifier or constraint names."""
    pointers = [p.identifier for p in item.bl_rna.properties if p.type == "POINTER"]
    values = [getattr(item, name) for name in pointers]
    if item.bl_rna.identifier == "NodesModifier" and item.node_group:
        values += modifier_inputs(item)
        inputs = [i for node in nodes_of(item.node_group) for i in node.inputs]
        values += [i.default_value for i in inputs if i.type in ("OBJECT", "COLLECTION")]
    for value in values:
        if isinstance(value, bpy.types.Object):
            yield value
        elif isinstance(value, bpy.types.Collection):
            yield from value.all_objects


def modifier_inputs(modifier):
    """What people chose for the inputs of Geometry Nodes."""
    if not hasattr(modifier, "properties"):  # Before Blender 5.3.
        return [modifier[key] for key in modifier.keys()]
    inputs = modifier.properties.inputs
    sockets = [getattr(inputs, p.identifier) for p in inputs.bl_rna.properties if p.type == "POINTER"]
    return [getattr(socket, "value", None) for socket in sockets]


def nodes_of(tree, seen=None):
    seen = set() if seen is None else seen
    if tree is None or tree in seen:
        return
    seen.add(tree)
    for node in tree.nodes:
        yield node
        yield from nodes_of(getattr(node, "node_tree", None), seen)


def is_animated(item, prefix=""):
    data = item.animation_data
    if data is None:
        return False
    curves = list(data.drivers)
    actions = [data.action, *(s.action for t in data.nla_tracks for s in t.strips)]
    for action in filter(None, actions):
        curves += curves_for(item, action)
    return any(c.data_path.startswith(prefix) for c in curves)


def place_changes(obj, seen):
    if obj in seen:
        return False
    seen = seen | {obj}
    paths = ("location", "rotation", "scale", "delta_", "constraints")
    if any(is_animated(obj, path) for path in paths) or len(obj.constraints) or obj.rigid_body:
        return True
    parent = obj.parent
    return bool(parent) and (place_changes(parent, seen)
                             or obj.parent_type != "OBJECT" and shape_changes(parent, seen))


def shape_changes(obj, seen):
    if obj.type == "ARMATURE":
        return is_animated(obj, "pose") or any(len(bone.constraints) for bone in obj.pose.bones)
    keys = getattr(obj.data, "shape_keys", None)
    if any(is_animated(item) for item in (obj.data, keys) if item):
        return True
    return any(is_live(obj, m, seen) for m in obj.modifiers)


def is_live(obj, modifier, seen=frozenset()):
    """Whether the result of a modifier can change by itself."""
    if not modifier.show_viewport:
        return False
    if modifier.type in TIMED or is_animated(obj, f'modifiers["{bpy.utils.escape_identifier(modifier.name)}"]'):
        return True
    if modifier.type == "NODES" and modifier.node_group:
        if any(n.bl_idname in TIMED_NODES for n in nodes_of(modifier.node_group)) or is_animated(modifier.node_group):
            return True
    seen = seen | {obj}
    return any(
        place_changes(other, seen) or modifier.type not in PLACE_ONLY and shape_changes(other, seen)
        for other in references(modifier) if other not in seen
    )


def mover_of(obj, seen=()):
    """The armature that moves an object, also through the object that it follows."""
    if obj is None or obj in seen:
        return None
    if obj.type == "ARMATURE":
        return obj
    others = [m.object for m in obj.modifiers if m.type == "ARMATURE"] + [obj.parent]
    others += [other for m in obj.modifiers for other in references(m)]
    return next(filter(None, (mover_of(other, (*seen, obj)) for other in others)), None)


def simulations(obj):
    return [m for m in obj.modifiers if m.type in ("CLOTH", "SOFT_BODY")]


def leave_disk_caches(shown, folder):
    """Simulations can keep their results beside the file, so work with a copy."""
    if any(m.point_cache.use_disk_cache for obj in shown for m in simulations(obj)):
        bpy.ops.wm.save_as_mainfile(filepath=os.path.join(folder, "copy.blend"), relative_remap=True)


def restart(obj, start, end):
    """Makes simulations forget what they did, and start at the first frame."""
    for modifier in simulations(obj):
        cache = modifier.point_cache
        if cache.is_baked:
            context = {"scene": bpy.context.scene, "active_object": obj, "object": obj, "point_cache": cache}
            with bpy.context.temp_override(**context):
                bpy.ops.ptcache.free_bake()
        # In this order, because the end is never before the start. Each change
        # empties the cache.
        cache.frame_end = 1048574
        cache.frame_start = start
        cache.frame_end = max(end, start + 1)


def points_of(obj):
    """Where the points of the finished shape are in the world."""
    evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    mesh = evaluated.to_mesh()
    points = np.empty(len(mesh.vertices) * 3, np.float32)
    mesh.vertices.foreach_get("co", points)
    evaluated.to_mesh_clear()
    matrix = np.array(evaluated.matrix_world)
    return points.reshape(-1, 3) @ matrix[:3, :3].T + matrix[:3, 3]


def record(shown, actions):
    """Turns motion that no bone makes into shape keys, one for each frame. Returns
    the name of the mesh and its animations, each with the frames of its keys."""
    layer = bpy.context.view_layer
    live = [o for o in shown if o.type in SHAPES and o.name in layer.objects
            and any(m.type != "ARMATURE" and is_live(o, m) for m in o.modifiers)]
    if not live:
        return []
    scene = bpy.context.scene
    frame = scene.frame_current
    groups = {}
    for obj in live:
        mover = mover_of(obj)
        own = [a for a in actions.get(mover, []) if curves_for(mover, a)]
        groups.setdefault((mover if own else None), []).append(obj)

    recorded = []
    for mover, group in groups.items():
        frames = {obj: [] for obj in group}
        bases = {}
        active = mover and mover.animation_data.action
        for action in actions[mover] if mover else [None]:
            start, end = frames_of(action) if action else (scene.frame_start, scene.frame_end)
            if mover:
                for bone in mover.pose.bones:
                    bone.matrix_basis.identity()
                assign(mover, action)
            old_range = scene.frame_start, scene.frame_end
            scene.frame_start, scene.frame_end = start, end
            for obj in group:
                restart(obj, start, end)
            for number in range(start, end + 1):
                scene.frame_set(number)
                for obj in group:
                    frames[obj].append((action, number, points_of(obj)))
                    if obj not in bases:
                        bases[obj] = still_mesh(obj)
            scene.frame_start, scene.frame_end = old_range
        if mover:
            mover.animation_data.action = None
            if active:
                assign(mover, active)
        for obj in group:
            result = recorded_object(obj, bases[obj], frames[obj])
            if result:
                recorded.append(result)
    scene.frame_set(frame)
    return recorded


def still_mesh(obj):
    """The finished shape as it is now, in the world."""
    depsgraph = bpy.context.evaluated_depsgraph_get()
    evaluated = obj.evaluated_get(depsgraph)
    mesh = bpy.data.meshes.new_from_object(evaluated, preserve_all_data_layers=True, depsgraph=depsgraph)
    mesh.transform(evaluated.matrix_world)
    if evaluated.matrix_world.is_negative:
        mesh.flip_normals()
    return mesh


def recorded_object(obj, mesh, frames):
    base = frames[0][2]
    if any(len(points) != len(base) for _, _, points in frames):
        warn(f"The motion of “{obj.name}” can't be recorded, because the number of its points changes. "
             "It stays as it is in the current frame: use modifiers that keep all points")
        return None
    size = max(np.abs(base).max(initial=0), 1e-6)
    if all(np.abs(points - base).max(initial=0) <= size * 1e-6 for _, _, points in frames):
        return None

    # A new object, because this one has parents, bones and modifiers that move it.
    name = obj.name
    obj.name = name + " (not recorded)"
    new = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(new)
    new.shape_key_add(name="Basis", from_mix=False)
    animations = {}
    keys = 0
    for action, number, points in frames:
        key = new.shape_key_add(name=f"{action.name if action else name} {number}", from_mix=False)
        key.data.foreach_set("co", points.ravel())
        keys += 1
        animations.setdefault(action.name if action else name, []).append((number, keys - 1))
    for child in obj.children:
        if child.visible_get():
            warn(f"“{child.name}” doesn't follow the recorded motion of “{name}”: give both the same parent")
    obj.hide_viewport = True
    return new, obj, mesh.name, keys, animations


# ---- Shapes, materials and pictures ----


def apply_modifiers(shown):
    layer = bpy.context.view_layer
    outlines = [o for o in shown if o.type in SHAPES - {"MESH"} and o.name in layer.objects]
    if outlines:
        for obj in layer.objects:
            obj.select_set(obj in outlines)
        layer.objects.active = outlines[0]
        bpy.ops.object.convert(target="MESH")
        for obj in bpy.context.selected_objects:
            if obj not in shown:
                shown.append(obj)

    meshes = []
    for obj in shown:
        others = [m for m in obj.modifiers if m.type != "ARMATURE" and m.show_viewport]
        if obj.type != "MESH" or not others:
            continue
        if obj.data.shape_keys and len(obj.data.shape_keys.key_blocks) > 1:
            names = ", ".join(f"“{m.name}”" for m in others)
            warn(f"“{obj.name}” has shape keys, so its modifiers {names} are left out: apply them before "
                 "adding shape keys, or remove the shape keys")
            continue
        meshes.append((obj, others, [m for m in obj.modifiers if m.type == "ARMATURE" and m.show_viewport]))
    # The exporter needs the shape without bones.
    for _, _, armatures in meshes:
        for modifier in armatures:
            modifier.show_viewport = False
    layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    new = [bpy.data.meshes.new_from_object(obj.evaluated_get(depsgraph), preserve_all_data_layers=True,
                                           depsgraph=depsgraph) for obj, _, _ in meshes]
    for mesh, (obj, others, armatures) in zip(new, meshes):
        obj.data = mesh
        for modifier in others:
            obj.modifiers.remove(modifier)
        for modifier in armatures:
            modifier.show_viewport = True


def prepare_pictures(shown, project):
    """Leaves out what is not in the project. Returns the materials that lost a picture."""
    lost = set()
    for obj in shown:
        for material in (slot.material for slot in obj.material_slots):
            if material is None or material in lost:
                continue
            if any(is_animated(owner) for owner in (material, material.node_tree) if owner):
                warn(f"The material “{material.name}” changes over time, but the model always looks the same: "
                     "remove the animation, or move parts with other materials instead")
            for node in nodes_of(material.node_tree):
                image = getattr(node, "image", None)
                if not isinstance(image, bpy.types.Image) or image.source == "GENERATED" or image.is_dirty:
                    continue
                name = file_name(image.filepath) or image.name
                inside = image.packed_file or is_inside(full_path(image), project)
                if not inside:
                    problem = ("is outside the project", "put it into the project")
                elif not image.size[0]:
                    problem = ("is missing or damaged", "put it back")
                else:
                    as_png(image, name)
                    continue
                node.image = None
                lost.add(material)
                warn(f"The picture “{name}” of “{obj.name}” {problem[0]}, so it is left out: {problem[1]}, "
                     "or pack it into the Blender file (File > External Data > Pack Resources)")
    return lost


def as_png(image, name):
    """The exporter keeps JPEG and WebP, which the engine can't read. It goes by
    the name, and converts whatever is not what the name says."""
    if image.source != "FILE":
        return
    if not image.packed_file:
        image.pack()
    image.filepath_raw = "//" + os.path.splitext(name)[0] + ".png"


# ---- The glTF file ----


def export(path):
    bpy.context.scene.render.fps_base = 1  # The exporter calculates with it the wrong way round.
    options = dict(
        filepath=path,
        export_format="GLB",
        use_visible=True,
        use_active_scene=True,
        export_animation_mode="ACTIONS",
        export_anim_single_armature=False,
        export_def_bones=True,
        export_force_sampling=True,
        export_morph=True,
        export_morph_normal=True,
        export_try_sparse_sk=False,
        export_pointclouds=False,
        export_yup=True,
    )
    known = bpy.ops.export_scene.gltf.get_rna_type().properties
    bpy.ops.export_scene.gltf(**{name: value for name, value in options.items() if name in known})


class Glb:
    def __init__(self, path):
        with open(path, "rb") as file:
            data = file.read()
        length = struct.unpack_from("<I", data, 12)[0]
        self.json = json.loads(data[20:20 + length])
        self.binary = bytearray(data[28 + length:])

    def write(self, path):
        self.binary += b"\0" * (-len(self.binary) % 4)
        self.json["buffers"][0]["byteLength"] = len(self.binary)
        text = json.dumps(self.json, ensure_ascii=False, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        parts = [struct.pack("<II", len(text), 0x4E4F534A), text,
                 struct.pack("<II", len(self.binary), 0x004E4942), self.binary]
        with open(path, "wb") as file:
            file.write(struct.pack("<4sII", b"glTF", 2, 12 + sum(map(len, parts))))
            file.writelines(parts)

    def floats(self, index):
        """A view of numbers with nothing between them, as the exporter writes them."""
        accessor = self.json["accessors"][index]
        start = self.json["bufferViews"][accessor["bufferView"]].get("byteOffset", 0) + accessor.get("byteOffset", 0)
        return np.frombuffer(self.binary, "<f4", accessor["count"], start)

    def add_floats(self, values, **facts):
        self.binary += b"\0" * (-len(self.binary) % 4)
        values = np.asarray(values, "<f4").ravel()
        views = self.json.setdefault("bufferViews", [])
        views.append({"buffer": 0, "byteOffset": len(self.binary), "byteLength": values.nbytes})
        self.binary += values.tobytes()
        accessors = self.json.setdefault("accessors", [])
        accessors.append({"bufferView": len(views) - 1, "componentType": FLOAT, "type": "SCALAR",
                          "count": len(values), **facts})
        return len(accessors) - 1

    def times(self, animation):
        return {sampler["input"] for sampler in animation["samplers"]}

    def correct_times(self, factor):
        for index in {i for animation in self.json.get("animations", []) for i in self.times(animation)}:
            accessor = self.json["accessors"][index]
            times = self.floats(index) * factor
            start = self.json["bufferViews"][accessor["bufferView"]].get("byteOffset", 0) + accessor.get("byteOffset", 0)
            self.binary[start:start + times.nbytes] = times.astype("<f4").tobytes()
            accessor["min"], accessor["max"] = [float(times.min())], [float(times.max())]

    def merge_animations(self):
        """An action that moves several objects is one animation."""
        merged = {}
        for animation in self.json.get("animations", []):
            first = merged.setdefault(animation["name"], animation)
            if first is animation:
                continue
            taken = {(c["target"].get("node"), c["target"]["path"]) for c in first["channels"]}
            offset = len(first["samplers"])
            first["samplers"] += animation["samplers"]
            for channel in animation["channels"]:
                if (channel["target"].get("node"), channel["target"]["path"]) not in taken:
                    first["channels"].append({**channel, "sampler": channel["sampler"] + offset})
        if merged:
            self.json["animations"] = list(merged.values())

    def add_recorded(self, mesh_name, keys, animations, rate):
        """Each frame is shown alone at its time, and mixed with the next one in between."""
        meshes = [i for i, mesh in enumerate(self.json.get("meshes", [])) if mesh["name"] == mesh_name]
        nodes = [i for i, node in enumerate(self.json["nodes"]) if node.get("mesh") in meshes]
        for name, frames in animations.items():
            all_animations = self.json.setdefault("animations", [])
            animation = next((a for a in all_animations if a["name"] == name), None)
            start = 0.0
            if animation is None:
                animation = {"name": name, "channels": [], "samplers": []}
                all_animations.append(animation)
            else:
                start = min(float(self.floats(i).min()) for i in self.times(animation))
            first = frames[0][0]
            times = [start + (number - first) / rate for number, _ in frames]
            weights = np.zeros((len(frames), keys), np.float32)
            for row, (_, key) in enumerate(frames):
                weights[row, key] = 1
            sampler = {
                "input": self.add_floats(times, min=[times[0]], max=[times[-1]]),
                "interpolation": "LINEAR",
                "output": self.add_floats(weights),
            }
            for node in nodes:
                animation["channels"].append(
                    {"sampler": len(animation["samplers"]), "target": {"node": node, "path": "weights"}})
            animation["samplers"].append(sampler)


def check_materials(glb, shown, lost):
    """Only a color or a picture comes through."""
    written = {m.get("name"): m for m in glb.json.get("materials", [])}
    for obj in shown:
        for material in (slot.material for slot in obj.material_slots):
            if material is None or material in lost or material.name not in written:
                continue
            colors = [node.inputs["Base Color"] for node in nodes_of(material.node_tree)
                      if node.type == "BSDF_PRINCIPLED"]
            texture = written[material.name].get("pbrMetallicRoughness", {}).get("baseColorTexture")
            if texture is None and any(color.is_linked for color in colors):
                warn(f"The color of the material “{material.name}” on “{obj.name}” is made by nodes that can't be "
                     "converted: bake it into a picture")


def convert(file, project, folder):
    if np is None:
        raise Stop("This Blender can't write glTF files, because it has no NumPy",
                   "install the package python3-numpy, or Blender from blender.org")
    open_file(file)
    remove_outside(project)
    make_all_local()
    if bpy.context.object and bpy.context.object.mode != "OBJECT":
        bpy.ops.object.mode_set(mode="OBJECT")
    shown = shown_objects()
    show_armatures(shown)
    check_objects(shown)
    if not any(obj.type in SHAPES for obj in shown):
        raise Stop("The file shows nothing that can be a model",
                   "add a mesh, make it visible in the scene that opens first, and save the file")
    check_drivers(shown)
    leave_disk_caches(shown, folder)
    actions = prepare_actions(shown)
    recorded = record(shown, actions)
    for new, old, *_ in recorded:
        shown[shown.index(old)] = new
    lost = prepare_pictures(shown, project)
    apply_modifiers(shown)
    extras = {}
    for action in dict.fromkeys(a for own in actions.values() for a in own):
        extras[action.name] = action_extras(action, [o for o, own in actions.items() if action in own])

    rate, factor = frame_rate(), bpy.context.scene.render.fps_base
    path = os.path.join(folder, "model.glb")
    export(path)
    glb = Glb(path)
    if factor != 1:
        glb.correct_times(factor)
    glb.merge_animations()
    for _, _, mesh, keys, animations in recorded:
        glb.add_recorded(mesh, keys, animations, rate)
    for animation in glb.json.get("animations", []):
        if animation["name"] in extras:
            animation.setdefault("extras", {})["isotope"] = extras[animation["name"]]
    check_materials(glb, shown, lost)
    glb.write(path)


def main():
    file, project, folder = sys.argv[sys.argv.index("--") + 1:]
    problem = details = None
    try:
        convert(file, project, folder)
    except Stop as stop:
        problem = {"message": stop.message, "fix": stop.fix}
        details = traceback.format_exc()
    except Exception:
        problem = {"message": f"Blender {bpy.app.version_string} could not convert the file",
                   "fix": "remove what was changed last, or update Blender; the log has the details"}
        details = traceback.format_exc()
    with open(os.path.join(folder, "report.json"), "w", encoding="utf-8") as report:
        json.dump({"warnings": warnings, "problem": problem, "details": details}, report)


main()
