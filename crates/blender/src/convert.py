# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Runs inside Blender, and writes a .blend file as glTF Binary.

    blender --background --factory-startup --disable-autoexec --python convert.py \
        -- file.blend project-folder result-folder

It writes `model.glb` and `report.json`. It must work in Blender 4.0 and later.
"""

import json
import os
import re
import shutil
import struct
import sys
import threading
import traceback

import bpy

try:
    import numpy as np
except ImportError:  # Ubuntu's Blender comes without it.
    np = None

FLOAT = 5126
WIDTHS = {"SCALAR": 1, "VEC3": 3, "VEC4": 4}
# What can be a mesh, and what is left out without a word.
SHAPES = {"MESH", "CURVE", "SURFACE", "META", "FONT"}
SILENT = {"ARMATURE", "EMPTY", "CAMERA", "LIGHT", "LIGHT_PROBE", "SPEAKER", "LATTICE"}
# Modifiers whose result changes by itself over time.
TIMED = {"BUILD", "CLOTH", "DYNAMIC_PAINT", "EXPLODE", "MESH_CACHE", "MESH_SEQUENCE_CACHE", "OCEAN",
         "SOFT_BODY", "WAVE"}
# The same for nodes of Geometry Nodes.
TIMED_NODES = {"GeometryNodeInputSceneTime", "GeometryNodeSimulationInput"}
# Modifiers that stay the same if only the shape of another object changes.
PLACE_ONLY = {"ARRAY", "BEVEL", "CAST", "DATA_TRANSFER", "DISPLACE", "MIRROR", "NORMAL_EDIT", "SCREW", "SIMPLE_DEFORM",
              "UV_PROJECT", "UV_WARP", "WARP"}
# What changes the place of an object.
PLACE = ("location", "rotation", "scale", "delta_", "constraints")
# As many as the engine takes: `MAX_SHAPES` in `assets::Skeleton`.
MAX_KEYS = 512
MAX_WARNINGS = 100

# The name of the colors of points that `prepare_colors` makes.
COLORS = "Isotope colors"
OR_PACK = "or pack it into the Blender file (File > External Data > Pack Resources)"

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
    """Forgets libraries, recorded shapes and volumes that are not in the project."""
    groups = {"Library": bpy.data.libraries, "CacheFile": bpy.data.cache_files, "Volume": bpy.data.volumes}
    paths = [(item, full_path(item)) for group in groups.values() for item in group if item.filepath]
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
        item = groups[group].get(name)
        if item:
            groups[group].remove(item)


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


def remove_readers(project):
    """Forgets modifiers and nodes that read files of their own, whose text or shape
    would become part of the model."""
    for obj in bpy.data.objects:
        for modifier in [m for m in obj.modifiers if m.type == "MESH_CACHE"]:
            path = bpy.path.abspath(modifier.filepath)
            if modifier.filepath and not is_inside(path, project):
                warn(f"“{file_name(path)}”, which moves “{obj.name}”, is outside the project, so it is left out: "
                     "put it into the project")
                obj.modifiers.remove(modifier)
    for tree in bpy.data.node_groups:
        # Other nodes can calculate the path.
        for node in [n for n in tree.nodes if n.bl_idname.startswith("GeometryNodeImport")]:
            warn(f"The node {node.bl_label} in “{tree.name}” is left out, because it could read any file of this "
                 "computer: apply its modifier")
            tree.nodes.remove(node)


# ---- What is shown ----


def shown_objects():
    """Those that people see, and those that they see through instances of collections."""
    layer = bpy.context.view_layer
    shown = [obj for obj in layer.objects if obj.visible_get()]
    for obj in shown:  # It grows meanwhile.
        if obj.instance_type == "COLLECTION" and obj.instance_collection:
            shown.extend(o for o in obj.instance_collection.all_objects if o not in shown)
    return shown


def show_movers(shown):
    """Artists often hide the armature or the empty that moves what they show."""
    layer = bpy.context.view_layer
    for obj in shown:  # It grows meanwhile.
        needed = [m.object for m in obj.modifiers if m.type == "ARMATURE"]
        needed.append(obj.parent)
        for mover in needed:
            if mover is None or mover in shown or not (mover.type == "ARMATURE" or is_moving_empty(mover)):
                continue
            mover.hide_viewport = False
            if mover.name not in bpy.context.scene.collection.objects:
                bpy.context.scene.collection.objects.link(mover)
            layer.update()
            mover.hide_set(False)
            shown.append(mover)


def is_moving_empty(obj):
    return obj.type == "EMPTY" and obj.instance_type == "NONE" and place_changes(obj, frozenset())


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
                if needs_python(curve.driver):
                    warn(f"“{obj.name}” has a driver with Python, which is never run, so its value doesn't "
                         "change: use a simple expression, or bake it into an action")
    for material in materials_of(shown):
        if any(needs_python(curve.driver) for curve in drivers_of(material)):
            warn(f"The material “{material.name}” has a driver with Python, which is never run, so its value doesn't "
                 "change: use a simple expression, or bake it into an action")


def needs_python(driver):
    return driver.type == "SCRIPTED" and not driver.is_simple_expression


def check_followers(shown, actions, recorded):
    """The exporter writes the motion of an object only for its own actions, but then
    with everything that moves it."""
    for obj in shown:
        if obj in recorded or not any(o in shown and o.type in SHAPES for o in (obj, *obj.children_recursive)):
            continue
        if obj not in actions and follows_others(obj):
            warn(f"“{obj.name}” is moved by a constraint or a driver, but has no action of its own, so it stays where "
                 "it is: use Object > Animation > Bake Action")
        parent = obj.parent
        if parent and parent not in shown and parent.type != "ARMATURE" and place_changes(parent, frozenset()):
            warn(f"“{obj.name}” doesn't move with “{parent.name}”, because that is hidden: show it, or make an "
                 "empty the parent of both")


def follows_others(obj):
    """Whether anything but an action changes the place of an object."""
    drivers = obj.animation_data.drivers if obj.animation_data else ()
    if any(c.data_path.startswith(PLACE) and not needs_python(c.driver) for c in drivers):
        return True
    targets = [other for c in obj.constraints if not c.mute for other in references(c) if other != obj]
    seen = frozenset([obj])
    return any(place_changes(other, seen) or shape_changes(other, seen) for other in targets)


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


def actions_of(owner):
    """Those that it uses, also as strips."""
    data = owner.animation_data
    if data is None:
        return []
    strips = [strip.action for track in data.nla_tracks for strip in track.strips]
    return [action for action in (data.action, *strips) if action]


def unused_for_looks(shown, unused):
    """The actions for each owner of a look. The nodes of all materials have the same names, so an action belongs
    to the only one that it fits, or to the only one of these that is animated."""
    found = {owner: [] for material in materials_of(shown) for owner in look_owners(material)}
    for action in unused:
        fitting = [owner for owner in found if fits(owner, action)]
        animated = [owner for owner in fitting if actions_of(owner)]
        for owners in (fitting, animated):
            if len(owners) == 1:
                found[owners[0]].append(action)
                break
    return found


def prepare_actions(shown):
    """Gives every action to what it moves, in a form that Blender exports under
    the name of the action. Returns the actions of each owner."""
    unused = [a for a in bpy.data.actions if a.users == int(a.use_fake_user)]
    found = {}
    owners = {owner: [a for a in unused if fits(owner, a)] for obj in shown
              for owner in filter(None, (obj, getattr(obj.data, "shape_keys", None)))}
    owners.update(unused_for_looks(shown, unused))
    for owner, fitting in owners.items():
        data = owner.animation_data
        if data and data.use_tweak_mode:
            data.use_tweak_mode = False
        own = list(dict.fromkeys([*actions_of(owner), *fitting]))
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
        if not marker.name or not marker.name.isprintable():
            warn(f"A marker at frame {marker.frame} of the action “{action.name}” is left out, because its name is "
                 "empty or has characters that nobody can see: rename it")
        elif start <= marker.frame <= end:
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
    if any(is_animated(obj, path) for path in PLACE) or len(obj.constraints) or obj.rigid_body:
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
    caches = [m.point_cache for obj in shown for m in simulations(obj)]
    caches += [system.point_cache for obj in shown for system in obj.particle_systems]
    world = bpy.context.scene.rigidbody_world
    if any(cache.use_disk_cache for cache in caches + ([world.point_cache] if world else [])):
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


def ranges_of(mover, actions):
    """The first and last frames to record: of each action, or else of the scene."""
    scene = bpy.context.scene
    return [frames_of(action) for action in actions[mover]] if mover else [(scene.frame_start, scene.frame_end)]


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

    lengths = {mover: sum(end - start + 1 for start, end in ranges_of(mover, actions)) for mover in groups}
    count = sum(length * (1 if mover else len(groups[mover])) for mover, length in lengths.items())
    if count > MAX_KEYS:
        names = ", ".join(f"“{obj.name}”" for obj in live)
        raise Stop(f"The motion of {names} would take {count} recorded frames, but a model can have {MAX_KEYS}",
                   "shorten the scene or the actions, or remove the simulation from some of them")

    recorded = []
    for mover, group in groups.items():
        frames = {obj: [] for obj in group}
        bases = {}
        active = mover and mover.animation_data.action
        for action, (start, end) in zip(actions[mover] if mover else [None], ranges_of(mover, actions)):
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


# ---- Colors and glow ----


def materials_of(shown):
    """Each with the name of the first object that has it."""
    return {slot.material: obj.name for obj in reversed(shown) for slot in obj.material_slots if slot.material}


def look_owners(material):
    """What the actions and drivers of a material belong to."""
    trees = [getattr(node, "node_tree", None) for node in nodes_of(material.node_tree)]
    return [owner for owner in dict.fromkeys([material, material.node_tree, *trees]) if owner]


def has_nodes(material):
    # Newer versions of Blender always use them.
    return bool(material.node_tree) and getattr(material, "use_nodes", True)


def drivers_of(material):
    return [c for owner in look_owners(material) if owner.animation_data for c in owner.animation_data.drivers]


def source(socket, groups=()):
    """Where an input gets its value: the output of a node, or an input without a link. `groups` are the nodes
    of the groups around it."""
    for _ in range(1000):  # Links can go in a circle.
        if not socket.is_output:
            if not socket.is_linked:
                break
            socket = socket.links[0].from_socket
        node = socket.node
        if node.type == "REROUTE":
            socket = node.inputs[0]
        elif node.type == "GROUP" and node.node_tree:
            ends = [n for n in node.node_tree.nodes if n.type == "GROUP_OUTPUT" and n.is_active_output]
            inner = [i for end in ends for i in end.inputs if i.identifier == socket.identifier]
            if not inner:
                break
            socket, groups = inner[0], (*groups, node)
        elif node.type == "GROUP_INPUT" and groups:
            outer = [i for i in groups[-1].inputs if i.identifier == socket.identifier]
            if not outer:
                break
            socket, groups = outer[0], groups[:-1]
        else:
            break
    return socket, groups


def before(places, ends=()):
    """Everything that inputs depend on: nodes and inputs without a link, each with the groups around it. It
    doesn't look further than the nodes `ends`."""
    found, left = [], list(places)
    while left:
        socket, groups = source(*left.pop(0))
        place = (socket.node if socket.is_output else socket), groups
        if place in found:
            continue
        found.append(place)
        if socket.is_output and socket.node not in ends:
            left += [(i, groups) for i in socket.node.inputs]
    return found


def constant(socket, groups, read):
    """A color or number that nothing calculates. `read` gets the place where it is."""
    found, _ = source(socket, groups)
    if found.is_output and found.node.type not in ("RGB", "VALUE") or found.type != socket.type:
        return None
    read.append(found)
    return list(found.default_value)[:3] if found.type == "RGBA" else found.default_value


def factors(socket, groups):
    """The inputs whose values are multiplied with each other, or only this one."""
    found, left = [], [(socket, groups)]
    for _ in range(1000):  # Links can go in a circle.
        if not left:
            break
        place = left.pop(0)
        output, inner = source(*place)
        node = output.node
        inputs = []
        if output.type != place[0].type:
            pass  # A number in place of a color, or the other way round.
        elif output.is_output and node.type == "MIX" and node.data_type == "RGBA" and node.blend_type == "MULTIPLY":
            if constant(node.inputs[0], inner, []) == 1:
                inputs = node.inputs[6:8]
        elif output.is_output and node.type == "MATH" and node.operation == "MULTIPLY":
            inputs = node.inputs[:2]
        if inputs:
            left += [(i, inner) for i in inputs]
        else:
            found.append(place)
    return found


def factor(socket, groups, read):
    """The same, or what a picture or the colors of points are multiplied with."""
    values = [constant(*place, read) for place in factors(socket, groups)]
    values = [value for value in values if value is not None]
    return np.prod(values, axis=0).tolist() if values else None


def reads_points(node):
    return node.type == "VERTEX_COLOR" or node.type == "ATTRIBUTE" and node.attribute_type == "GEOMETRY"


def point_colors(place, output="Color"):
    """The name of the Color Attribute that an input shows, or None. An empty one is the active one."""
    found, _ = source(*place)
    if not found.is_output or not reads_points(found.node) or found.name != output:
        return None
    return found.node.layer_name if found.node.type == "VERTEX_COLOR" else found.node.attribute_name or None


def kinds_of(material, place):
    """Where the `factors` of a color come from."""
    # What places a picture, such as a UV map, is not a color.
    pictures = [node for node in nodes_of(material.node_tree) if node.type == "TEX_IMAGE"]
    kinds = []
    for part in factors(*place):
        behind = [node for node, _ in before([part], pictures) if isinstance(node, bpy.types.Node)]
        if constant(*part, []) is not None:
            kinds.append("number")
        elif point_colors(part) is not None:
            kinds.append("points")
        elif any(reads_points(node) for node in behind):
            kinds.append("mixed points")
        elif any(node in pictures and node.image for node in behind):
            kinds.append("picture")
        else:
            kinds.append("nodes")
    return kinds


def shaders_of(material):
    """The nodes that make the color and the glow, as the exporter chooses them, and the input that they lead to."""
    nodes = material.node_tree.nodes
    surface = [(n.inputs["Surface"], ()) for n in nodes if n.type == "OUTPUT_MATERIAL" and n.is_active_output][:1]
    found = [(node, groups) for node, groups in before(surface) if isinstance(node, bpy.types.Node) and not node.mute]
    first = {kind: next((place for place in found if place[0].type == kind), None)
             for kind in ("BSDF_PRINCIPLED", "EMISSION")}
    return first["BSDF_PRINCIPLED"], first["EMISSION"] or first["BSDF_PRINCIPLED"], surface


def look_inputs(material):
    """The inputs for the color, the alpha, the glow and its strength, each with the groups around it."""
    color, glow, _ = shaders_of(material)
    inputs = [(color, "Base Color"), (color, "Alpha")]
    names = ("Color", "Strength") if glow and glow[0].type == "EMISSION" else ("Emission Color", "Emission Strength")
    inputs += [(glow, name) for name in names]
    return [shader and (shader[0].inputs[name], shader[1]) for shader, name in inputs]


def look_of(material, read):
    """Its color with alpha and its glow, or None for what it doesn't have or what nodes calculate."""
    if not has_nodes(material):
        return [*material.diffuse_color[:3], 1.0], None
    color, alpha, glow, strength = look_inputs(material)
    if color:
        color, alpha = factor(*color, read), factor(*alpha, read)
        # Then it is a picture or the colors of points.
        color = [*([1.0] * 3 if color is None else color), 1.0 if alpha is None else alpha]
        color = [min(max(n, 0.0), 1.0) for n in color]
    if glow:
        own = []
        kinds = set(kinds_of(material, glow))
        color_of_glow, strength = factor(*glow, own), factor(*strength, own)
        if kinds <= {"number", "picture"} and strength is not None:
            read += own
            glow = [max(n * strength, 0.0) for n in color_of_glow or [1.0] * 3]
        else:
            glow = None
    return color, glow


def path_of(tree, curve):
    """The node or socket whose value a curve changes. Its own path can have the name or the number of a socket."""
    try:
        return tree.path_resolve(curve.data_path.rpartition(".")[0]).path_from_id()
    except (AttributeError, ValueError):
        return ""


def check_looks(materials):
    """Reports animated nodes that `look_of` can't read."""
    for material, name in materials.items():
        if not has_nodes(material):
            continue
        *shaders, surface = shaders_of(material)
        ends = [shader[0] for shader in shaders if shader]
        places = before(surface, ends) + before(filter(None, look_inputs(material)))
        read = []
        look_of(material, read)
        read = {(socket.id_data, socket.path_from_id()) for socket in read}
        places = {(place.id_data, place.path_from_id()) for place, _ in places if place not in ends}
        for tree in look_owners(material)[1:]:
            curves = [c for action in actions_of(tree) for c in curves_for(tree, action)]
            curves += tree.animation_data.drivers if tree.animation_data else []
            paths = {path_of(tree, curve) for curve in curves} - {path for owner, path in read if owner == tree}
            own = [path for owner, path in places if owner == tree]
            if any(path == place or path.startswith(place + ".") for path in paths for place in own):
                warn(f"The material “{material.name}” on “{name}” changes over time in a way that is left out, such as "
                     "a moved picture or a color that other nodes calculate: animate Base Color, Alpha, Emission Color "
                     "or Emission Strength of a Principled BSDF instead")
                break


def keep_values(actions):
    """What the actions change, as it is before any other of them plays."""
    kept = {}
    for owner, own in actions.items():
        for path in {curve.data_path for action in own for curve in curves_for(owner, action)}:
            if resolves(owner, path):
                value = owner.path_resolve(path)
                kept[owner, path] = value[:] if hasattr(value, "__len__") and not isinstance(value, str) else value
    return kept


def put_back(kept):
    for (owner, path), value in kept.items():
        holder, _, last = path.rpartition(".")
        try:
            if path.endswith('"]'):  # A property that people added.
                start = path.rindex('["')
                holder, last = path[:start], bpy.utils.unescape_identifier(path[start + 2:-2])
                (owner.path_resolve(holder) if holder else owner)[last] = value
            else:
                setattr(owner.path_resolve(holder) if holder else owner, last, value)
        except (AttributeError, TypeError, ValueError):
            pass  # Nobody can change it, such as one that is linked.


def record_looks(materials, actions, kept):
    """The look of each material in every frame, by the name of the animation. Afterwards, the file is no longer
    as it was, so this comes last."""
    def play(action):
        for owner, own in actions.items():
            owner.animation_data.use_nla = False
            owner.animation_data.action = None
            if action in own:
                assign(owner, action)
        put_back(kept)

    def look(materials, start, end):
        frames = {material: [] for material in materials}
        for number in range(start, end + 1):
            bpy.context.scene.frame_set(number)
            depsgraph = bpy.context.evaluated_depsgraph_get()
            for material in materials:
                frames[material].append((number, look_of(material.evaluated_get(depsgraph), [])))
        return frames

    recorded = {}
    # A driver can follow anything that moves.
    driven = [material for material in materials if drivers_of(material)]
    for action in dict.fromkeys(a for own in actions.values() for a in own):
        own = [m for m in materials if m in driven or any(action in actions.get(o, ()) for o in look_owners(m))]
        if own:
            play(action)
            recorded[action.name] = look(own, *frames_of(action))
    # Without any action, these change with the time of the scene.
    timed = [m for m in driven if any(re.search(r"\bframe\b", c.driver.expression) for c in drivers_of(m))]
    if timed and not any(material in frames for frames in recorded.values() for material in timed):
        play(None)
        scene = bpy.context.scene
        for material, frames in look(timed, scene.frame_start, scene.frame_end).items():
            recorded[material.name] = {material: frames}
    return recorded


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


def prepare_colors(shown):
    """Gives each mesh the colors of its points that its materials show, and no others. Returns these materials.
    The engine multiplies with the colors of each point, but Blender shows only those that a material uses."""
    colored = {}
    for material in materials_of(shown):
        color, alpha = look_inputs(material)[:2] if has_nodes(material) else (None, None)
        if color:
            names = [[point_colors(place, output) for place in factors(*start)]
                     for start, output in ((color, "Color"), (alpha, "Alpha"))]
            names = [[name for name in own if name is not None] for own in names]
            if any(names):
                colored[material] = names
    groups = {}
    for obj in shown:
        if obj.type == "MESH":
            # Objects can share a mesh, but not the materials.
            uses = [colored.get(slot.material) for slot in obj.material_slots]
            same = groups.setdefault(obj.data, [])
            own = next((group for group in same if group[0] == uses), None)
            if own is None:
                same.append(own := (uses, []))
            own[1].append(obj)
    for mesh, same in groups.items():
        for uses, objects in same:
            new = mesh if uses is same[-1][0] else mesh.copy()
            for obj in objects:
                obj.data = new
            join_colors(objects[0], uses)
    looks = {material.name: look_of(material, [])[0] for material in colored}
    # The exporter of Blender 4.1 goes by the name in the material.
    for material in colored:
        for node in nodes_of(material.node_tree):
            if node.type == "VERTEX_COLOR":
                node.layer_name = COLORS
            # Others can say where a picture is, as a UV map.
            elif reads_points(node) and any(node.outputs[name].is_linked for name in ("Color", "Alpha")):
                node.attribute_name = COLORS
        if not colored[material][0]:
            show_colors(material)
    return looks


def show_colors(material):
    """The exporter writes no colors of points for a material that only has their alpha."""
    shader, _ = look_inputs(material)[0]
    tree = shader.id_data
    node = tree.nodes.new("ShaderNodeVertexColor")
    node.name = node.layer_name = COLORS
    output = node.outputs["Color"]
    if shader.is_linked:
        mix = tree.nodes.new("ShaderNodeMix")
        mix.data_type, mix.blend_type = "RGBA", "MULTIPLY"
        mix.inputs[0].default_value = 1
        tree.links.new(shader.links[0].from_socket, mix.inputs[6])
        tree.links.new(output, mix.inputs[7])
        output = mix.outputs[2]
    tree.links.new(output, shader)


def put_colors_back(materials):
    """Otherwise, nobody sees any longer that an action changes the color."""
    # Materials can share a group of nodes.
    for node in dict.fromkeys(n for m in materials for n in nodes_of(m.node_tree) if n.name == COLORS):
        if node.outputs["Color"].links[0].to_node.type != "MIX":
            node.id_data.nodes.remove(node)


def join_colors(obj, uses):
    """Materials of a mesh can show different colors, but the engine reads only one for each point."""
    mesh = obj.data
    colors = np.ones((len(mesh.loops), 4), np.float32)
    faces = np.empty(len(mesh.polygons), np.int32)
    mesh.polygons.foreach_get("material_index", faces)
    sizes = np.empty(len(mesh.polygons), np.int32)
    mesh.polygons.foreach_get("loop_total", sizes)
    material_of = np.repeat(faces, sizes)
    for index, names in enumerate(uses):
        corners = material_of == index
        for part, own in zip((slice(0, 3), slice(3, 4)), names or ()):
            for name in own if corners.any() else ():
                values = corner_colors(mesh, name, sizes)
                if values is None:
                    warn(f"The material “{obj.material_slots[index].material.name}” uses the Color Attribute "
                         f"“{name}”, but “{obj.name}” has none with this name, so it is left out: add it in the "
                         "properties of the mesh, or correct the name in the material")
                else:
                    colors[corners, part] *= np.clip(values[corners, part], 0, 1)
    while len(mesh.color_attributes):
        mesh.color_attributes.remove(mesh.color_attributes[0])
    if any(uses):
        mesh.color_attributes.new(COLORS, "FLOAT_COLOR", "CORNER").data.foreach_set("color", colors.ravel())
        mesh.color_attributes.render_color_index = mesh.color_attributes.active_color_index = 0


def corner_colors(mesh, name, sizes):
    """The colors of a mesh for each corner of its faces, or None if it has none with this name."""
    index = mesh.color_attributes.render_color_index
    if not name and 0 <= index < len(mesh.color_attributes):
        name = mesh.color_attributes[index].name
    attribute = mesh.attributes.get(name)
    if attribute is None or attribute.data_type not in ("FLOAT_COLOR", "BYTE_COLOR"):
        return None
    values = np.empty(len(attribute.data) * 4, np.float32)
    attribute.data.foreach_get("color", values)
    values = values.reshape(-1, 4)
    if attribute.domain == "POINT":
        points = np.empty(len(mesh.loops), np.int32)
        mesh.loops.foreach_get("vertex_index", points)
        return values[points]
    return np.repeat(values, sizes, axis=0) if attribute.domain == "FACE" else values


def prepare_pictures(shown, project):
    """Forgets what is not in the project, also for modifiers. Returns the materials that lost a picture."""
    names = materials_of(shown)
    owners = {}
    for material in bpy.data.materials:
        for node in nodes_of(material.node_tree):
            owners.setdefault(getattr(node, "image", None), []).append(material)
    lost = set()
    for image, users in bpy.data.user_map(subset=set(bpy.data.images)).items():
        if image.source == "GENERATED" or image.is_dirty:
            continue
        name = file_name(image.filepath) or image.name
        if image.source not in ("FILE", "VIEWER"):
            problem = ("is a film, a sequence or made of tiles", "use a single picture")
        elif not image.packed_file and not is_inside(full_path(image), project):
            problem = ("is outside the project", f"put it into the project, {OR_PACK}")
        elif image in owners and not image.size[0]:
            problem = ("is missing or damaged", f"put it back, {OR_PACK}")
        else:
            if image in owners:
                as_png(image, name)
            continue
        materials = owners.get(image, [])
        lost.update(materials)
        # Nobody misses a picture that artists only look at, such as a drawing behind the model.
        used_by = [names.get(m, m.name) for m in materials]
        used_by += [user.name for user in users if isinstance(user, (bpy.types.Texture, bpy.types.GeometryNodeTree))]
        if used_by:
            warn(f"The picture “{name}” of “{used_by[0]}” {problem[0]}, so it is left out: {problem[1]}")
        bpy.data.images.remove(image)
    return lost


def as_png(image, name):
    """The exporter keeps WebP, which the engine can't read, and JPEG. It goes by
    the name, and converts whatever is not what the name says."""
    if not image.packed_file:
        image.pack()
    image.filepath_raw = "//" + os.path.splitext(name)[0] + ".png"


# ---- The glTF file ----


def moves_bones(owner, action):
    return any(c.data_path.startswith("pose.") for c in curves_for(owner, action))


def export(path, bones_move):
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
        # Those of `prepare_colors`. Blender 4.0 always exports them.
        export_vertex_color="ACTIVE",
        export_all_vertex_colors=False,
        export_active_vertex_color_when_no_material=False,
        # Bones without actions stay as the artist posed them.
        export_rest_position_armature=bones_move,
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
        return np.frombuffer(self.binary, "<f4", accessor["count"] * WIDTHS[accessor["type"]], start)

    def add_floats(self, values, kind="SCALAR", **facts):
        self.binary += b"\0" * (-len(self.binary) % 4)
        values = np.asarray(values, "<f4").ravel()
        views = self.json.setdefault("bufferViews", [])
        views.append({"buffer": 0, "byteOffset": len(self.binary), "byteLength": values.nbytes})
        self.binary += values.tobytes()
        accessors = self.json.setdefault("accessors", [])
        accessors.append({"bufferView": len(views) - 1, "componentType": FLOAT, "type": kind,
                          "count": len(values) // WIDTHS[kind], **facts})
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

    def keep_colors(self, colored):
        """Takes the colors of points out of what shows none of them. `colored` has for each material that does
        what its colors are multiplied with, which the exporter doesn't always find."""
        known = self.json.get("materials", [])
        for primitive in (p for mesh in self.json["meshes"] for p in mesh["primitives"]):
            material = known[primitive["material"]] if "material" in primitive else {}
            if material.get("name") not in colored:
                for name in [n for n in primitive["attributes"] if n.startswith("COLOR_")]:
                    del primitive["attributes"][name]
        for material in known:
            if material.get("name") in colored:
                material.setdefault("pbrMetallicRoughness", {})["baseColorFactor"] = colored[material["name"]]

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

    def remove_needless_motion(self):
        """Every other object that moves becomes a bone of the engine, and a model can have only a few of these."""
        nodes = self.json["nodes"]
        parents = {child: index for index, node in enumerate(nodes) for child in node.get("children", [])}
        bones = {bone for skin in self.json.get("skins", []) for bone in skin["joints"]}
        # What points follow, and everything around it.
        shows = set()
        for index, node in enumerate(nodes):
            if index in bones or "mesh" in node and "skin" not in node:
                while index is not None and index not in shows:
                    shows.add(index)
                    index = parents.get(index)
        animations = self.json.get("animations", [])
        for animation in animations:
            animation["channels"] = [c for c in animation["channels"] if c["target"]["path"] == "weights"
                                     or c["target"]["node"] in bones or self.changes(animation, c)]
        movers = bones | {c["target"]["node"] for a in animations for c in a["channels"]
                          if c["target"]["path"] != "weights"} & shows

        def matters(animation, channel):
            index = channel["target"]["node"]
            if channel["target"]["path"] == "weights" or index in movers:
                return True
            if "skin" in nodes[index]:
                warn(f"“{nodes[index]['name']}” stays where its bones hold it in “{animation['name']}”: "
                     "move its armature instead")
            while index is not None and index not in movers:
                index = parents.get(index)
            return index is not None  # It can be an attachment point.

        for animation in animations:
            animation["channels"] = [c for c in animation["channels"] if matters(animation, c)]
        self.json["animations"] = [a for a in self.json.get("animations", []) if a["channels"]]
        if not self.json["animations"]:
            del self.json["animations"]

    def changes(self, animation, channel):
        """Whether an object is ever somewhere else than without the animation."""
        path = channel["target"]["path"]
        rest = {"translation": [0, 0, 0], "rotation": [0, 0, 0, 1], "scale": [1, 1, 1]}[path]
        rest = np.array(self.json["nodes"][channel["target"]["node"]].get(path, rest))
        values = self.floats(animation["samplers"][channel["sampler"]]["output"]).reshape(-1, len(rest))
        if path == "rotation":  # The opposite numbers are the same rotation.
            values = np.where((values @ rest)[:, None] < 0, -values, values)
        return np.abs(values - rest).max() > 1e-5 * max(1, np.abs(rest).max())

    def animation(self, name):
        """A new one if there is none yet, and the time when it starts."""
        animations = self.json.setdefault("animations", [])
        found = next((a for a in animations if a["name"] == name), None)
        if found:
            return found, min(float(self.floats(i).min()) for i in self.times(found))
        animations.append({"name": name, "channels": [], "samplers": []})
        return animations[-1], 0.0

    def add_looks(self, recorded, rests, rate):
        """Adds what changes of materials. `rests` are their looks while nothing plays."""
        known = self.json.get("materials", [])
        for part in (0, 1):
            rest_of = {material: rest[part] for material, rest in rests.items()}
            tracks = {}
            for name, frames_of_all in recorded.items():
                for material, frames in frames_of_all.items():
                    values = [look[part] for _, look in frames]
                    rest = rest_of[material]
                    if rest is None or None in values:
                        continue
                    if np.abs(np.array(values) - rest).max() > 1e-5 * max(1, *rest):
                        tracks.setdefault(material, []).append((name, [number for number, _ in frames], values))
            for material, all_values in tracks.items():
                everything = np.array([rest_of[material], *(row for _, _, values in all_values for row in values)])
                written = [(i, m) for i, m in enumerate(known) if m.get("name") == material.name]
                strength = 1.0
                for _, own in written:
                    if part == 0:
                        own.setdefault("pbrMetallicRoughness", {})["baseColorFactor"] = rest_of[material]
                        if np.ptp(everything[:, 3]) > 1e-5 and own.get("alphaMode", "OPAQUE") == "OPAQUE":
                            own["alphaMode"] = "BLEND"
                    else:  # A color has only numbers up to 1.
                        strength = max(1.0, float(everything.max()))
                        own["emissiveFactor"] = [n / strength for n in rest_of[material]]
                        extension = "KHR_materials_emissive_strength"
                        own.setdefault("extensions", {})[extension] = {"emissiveStrength": strength}
                        self.use_extension(extension)
                for name, numbers, values in all_values if written else ():
                    self.add_look(name, numbers, np.array(values) / strength, [index for index, _ in written], rate)

    def add_look(self, name, numbers, values, materials, rate):
        """Colors have four values for each frame, and glows three."""
        self.use_extension("KHR_animation_pointer")
        animation, start = self.animation(name)
        # Without those that are the same as the ones around them.
        differs = np.any(values[1:] != values[:-1], axis=1)
        needed = np.concatenate(([True], differs)) | np.concatenate((differs, [True]))
        times = [start + (number - numbers[0]) / rate for number, is_needed in zip(numbers, needed) if is_needed]
        is_color = values.shape[1] == 4
        path = "pbrMetallicRoughness/baseColorFactor" if is_color else "emissiveFactor"
        for index in materials:
            pointer = {"KHR_animation_pointer": {"pointer": f"/materials/{index}/{path}"}}
            animation["channels"].append(
                {"sampler": len(animation["samplers"]), "target": {"path": "pointer", "extensions": pointer}})
        animation["samplers"].append({
            "input": self.add_floats(times, min=[times[0]], max=[times[-1]]),
            "interpolation": "LINEAR",
            "output": self.add_floats(values[needed], "VEC4" if is_color else "VEC3"),
        })

    def use_extension(self, name):
        used = self.json.setdefault("extensionsUsed", [])
        if name not in used:
            used.append(name)

    def add_recorded(self, mesh_name, keys, animations, rate):
        """Each frame is shown alone at its time, and mixed with the next one in between."""
        meshes = [i for i, mesh in enumerate(self.json.get("meshes", [])) if mesh["name"] == mesh_name]
        nodes = [i for i, node in enumerate(self.json["nodes"]) if node.get("mesh") in meshes]
        for name, frames in animations.items():
            animation, start = self.animation(name)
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


def check_materials(glb, materials, lost):
    """Only numbers, pictures and the colors of points come through."""
    written = {m.get("name"): m for m in glb.json.get("materials", [])}
    for material, name in materials.items():
        own = written.get(material.name)
        if own is None or not has_nodes(material):
            continue
        color, _, glow, strength = look_inputs(material)
        kinds = kinds_of(material, color) if color else []
        texture = own.get("pbrMetallicRoughness", {}).get("baseColorTexture")
        if material in lost:
            pass
        elif "mixed points" in kinds:
            warn(f"The material “{material.name}” on “{name}” mixes the colors of points in a way that can't be "
                 "converted: connect the Color Attribute to Base Color, alone or through a Mix Color node with Multiply "
                 "and a Factor of 1, or bake the color into a picture")
        elif "nodes" in kinds or "picture" in kinds and texture is None:
            warn(f"The color of the material “{material.name}” on “{name}” is made by nodes that can't be "
                 "converted: bake it into a picture")
        # Otherwise, all of it would glow.
        if glow and "emissiveFactor" in own:
            kinds = set(kinds_of(material, glow))
            if (not kinds <= {"number", "picture"} or "picture" in kinds and "emissiveTexture" not in own
                    or factor(*strength, []) is None):
                own.pop("emissiveFactor")
                own.pop("emissiveTexture", None)
                if material not in lost:
                    warn(f"The glow of the material “{material.name}” on “{name}” is made by nodes that can't be "
                         "converted, so it is left out: connect a picture or a color to Emission Color, and give "
                         "Emission Strength a number")


def nothing():
    return Stop("The file shows nothing that can be a model",
                "add a mesh, make it visible in the scene that opens first, and save the file")


def convert(file, project, folder):
    if np is None:
        raise Stop("This Blender can't write glTF files, because it has no NumPy",
                   "install the package python3-numpy, or Blender from blender.org")
    open_file(file)
    remove_outside(project)
    make_all_local()
    remove_readers(project)
    if bpy.context.object and bpy.context.object.mode != "OBJECT":
        bpy.ops.object.mode_set(mode="OBJECT")
    shown = shown_objects()
    show_movers(shown)
    lost = prepare_pictures(shown, project)  # Before a modifier can use them.
    check_objects(shown)
    if not any(obj.type in SHAPES for obj in shown):
        raise nothing()
    check_drivers(shown)
    leave_disk_caches(shown, folder)
    actions = prepare_actions(shown)
    kept = keep_values(actions)
    moving = {m: name for m, name in materials_of(shown).items() if any(is_animated(o) for o in look_owners(m))}
    check_looks(moving)
    recorded = record(shown, actions)
    check_followers(shown, actions, {old for _, old, *_ in recorded})
    for new, old, *_ in recorded:
        shown[shown.index(old)] = new
    apply_modifiers(shown)
    depsgraph = bpy.context.evaluated_depsgraph_get()
    rests = {material: look_of(material.evaluated_get(depsgraph), []) for material in moving}
    colored = prepare_colors(shown)
    extras = {}
    for action in dict.fromkeys(a for own in actions.values() for a in own):
        extras[action.name] = action_extras(action, [o for o, own in actions.items() if action in own])

    rate, fps_base = frame_rate(), bpy.context.scene.render.fps_base
    path = os.path.join(folder, "model.glb")
    export(path, any(moves_bones(owner, action) for owner, own in actions.items() for action in own))
    put_colors_back(materials_of(shown))
    glb = Glb(path)
    if not glb.json.get("meshes"):  # Modifiers can leave no points.
        raise nothing()
    if fps_base != 1:
        glb.correct_times(fps_base)
    glb.keep_colors(colored)
    glb.merge_animations()
    glb.remove_needless_motion()
    for _, _, mesh, keys, animations in recorded:
        glb.add_recorded(mesh, keys, animations, rate)
    if moving:
        glb.add_looks(record_looks(moving, actions, kept), rests, rate)
    for animation in glb.json.get("animations", []):
        if animation["name"] in extras:
            animation.setdefault("extras", {})["isotope"] = extras[animation["name"]]
    check_materials(glb, materials_of(shown), lost)
    glb.write(path)


def end_with_parent(folder):
    """The input closes when the program that started Blender is gone, however it ended."""
    def wait():
        os.read(0, 1)
        shutil.rmtree(folder, ignore_errors=True)
        os._exit(1)

    threading.Thread(target=wait, daemon=True).start()


def main():
    file, project, folder = sys.argv[sys.argv.index("--") + 1:]
    end_with_parent(folder)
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
        more = len(warnings) - MAX_WARNINGS
        if more > 0:
            warnings[MAX_WARNINGS:] = [f"There are {more} more warnings: correct these first"]
        json.dump({"warnings": warnings, "problem": problem, "details": details}, report)


main()
