# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes the default player: player.blend to look at and change, and player.glb
for the engine. Both replace the files that are there, also changes made by hand.

    pip install bpy==5.3.1 pillow
    python player.py <folder>
"""

import math
import os
import random
import sys

import bpy  # Before the other modules of Blender, which come with it.
import bmesh
from mathutils import Euler, Matrix, Vector
from PIL import Image, ImageDraw

FOLDER = os.path.abspath(sys.argv[1])
FPS = 30
FRONT = Vector((0, -1, 0))
SIDES = {"L": 1, "R": -1}

HIP = Vector((0.095, 0, 0.90))
ANKLE = Vector((0.095, 0, 0.09))
SHOULDER = Vector((0.185, 0.005, 1.42))
ARM = Vector((1, 0, -1)).normalized()
UPPER_ARM, FOREARM = 0.29, 0.26

# ---------------------------------------------------------------- Picture

SKIN, HAIR = (205, 156, 122), (62, 44, 34)
JACKET, SHIRT = (58, 96, 112), (196, 190, 172)
TROUSERS, LEATHER = (92, 88, 74), (48, 42, 38)
ACCENT = (206, 126, 44)

# Where each part is in the picture, in pixels: left, top, right, bottom.
PARTS = {
    "head": (0, 0, 256, 192),
    "torso": (0, 192, 256, 448),
    "arm": (256, 0, 384, 192),
    "leg": (384, 0, 512, 256),
    "boot": (256, 256, 384, 384),
    "foot": (384, 256, 512, 384),
    "hand": (256, 192, 384, 256),
    "nose": (264, 200, 268, 204),
}


def paint(path):
    image = Image.new("RGB", (512, 512), LEATHER)
    draw = ImageDraw.Draw(image)

    def box(part, area, color):
        """Fills a part of a part, given from 0 to 1."""
        left, top, right, bottom = PARTS[part]
        w, h = right - left, bottom - top
        a, b, c, d = area
        draw.rectangle(
            (left + a * w, top + b * h, left + c * w - 1, top + d * h - 1), fill=color
        )

    def shade(color, by):
        return tuple(max(0, min(255, round(c * by))) for c in color)

    whole = (0, 0, 1, 1)
    # The middle of each part is its front. The head goes from top to neck.
    box("head", whole, SKIN)
    box("head", (0, 0, 1, 0.3), HAIR)
    box("head", (0, 0, 0.27, 0.62), HAIR)
    box("head", (0.73, 0, 1, 0.62), HAIR)
    box("head", (0.27, 0.3, 0.31, 0.46), HAIR)
    box("head", (0.69, 0.3, 0.73, 0.46), HAIR)
    box("head", (0.31, 0.63, 0.69, 0.8), shade(SKIN, 0.88))
    for middle in (0.435, 0.565):
        box("head", (middle - 0.04, 0.385, middle + 0.04, 0.405), HAIR)
        box("head", (middle - 0.034, 0.425, middle + 0.034, 0.465), (232, 228, 220))
        box("head", (middle - 0.013, 0.425, middle + 0.013, 0.465), (48, 62, 70))
        box("head", (middle - 0.034, 0.465, middle + 0.034, 0.475), shade(SKIN, 0.75))
    box("head", (0.455, 0.645, 0.545, 0.665), (140, 84, 72))

    box("torso", whole, JACKET)
    box("torso", (0.455, 0, 0.545, 0.14), SHIRT)
    box("torso", (0.494, 0.14, 0.506, 0.64), shade(JACKET, 0.55))
    box("torso", (0, 0.3, 1, 0.34), ACCENT)
    for left in (0.34, 0.56):
        box("torso", (left, 0.38, left + 0.1, 0.5), shade(JACKET, 0.82))
        box("torso", (left, 0.38, left + 0.1, 0.4), shade(JACKET, 0.62))
    box("torso", (0, 0.64, 1, 0.71), LEATHER)
    box("torso", (0.465, 0.635, 0.535, 0.715), (170, 160, 130))
    box("torso", (0, 0.71, 1, 1), TROUSERS)

    box("arm", whole, JACKET)
    box("arm", (0, 0.36, 1, 0.4), ACCENT)
    box("arm", (0, 0.92, 1, 1), shade(JACKET, 0.65))
    box("leg", whole, TROUSERS)
    box("leg", (0.3, 0.45, 0.7, 0.66), shade(TROUSERS, 0.8))
    box("leg", (0.3, 0.45, 0.7, 0.465), shade(TROUSERS, 0.6))
    box("boot", whole, LEATHER)
    box("boot", (0, 0, 1, 0.14), shade(LEATHER, 1.5))
    for row in range(4):
        top = 0.25 + row * 0.17
        box("boot", (0.42, top, 0.58, top + 0.05), shade(LEATHER, 2.2))
    box("foot", whole, LEATHER)
    box("foot", (0, 0, 0.17, 1), shade(LEATHER, 0.55))
    box("hand", whole, SKIN)

    # Cloth and skin are never quite even. Always the same, so files don't change.
    dice = random.Random(1)
    pixels = image.load()
    for y in range(0, 512, 2):
        for x in range(0, 512, 2):
            by = dice.uniform(0.94, 1.06)
            for dy in range(2):
                for dx in range(2):
                    pixels[x + dx, y + dy] = shade(pixels[x + dx, y + dy], by)
    image.save(path)


# ---------------------------------------------------------------- Shape


class Shape:
    def __init__(self):
        self.points, self.weights = [], []
        self.faces, self.places = [], []

    def point(self, at, weights):
        self.points.append(Vector(at))
        self.weights.append(weights)
        return len(self.points) - 1

    def loft(self, part, rings, weights, closed=(True, True)):
        """A skin over rings of points, which all have as many. The first point
        of a ring is at the left edge of the part's picture, the first ring at
        its top."""
        left, top, right, bottom = PARTS[part]
        length = [0.0]
        for a, b in zip(rings, rings[1:]):
            middle = [sum(ring, Vector()) / len(ring) for ring in (a, b)]
            length.append(length[-1] + (middle[1] - middle[0]).length)

        def place(u, v):
            # Half a pixel away from the edge, where the next part begins.
            x = left + 1 + u * (right - left - 2)
            y = top + 1 + v * (bottom - top - 2)
            return (x / 512, 1 - y / 512)

        sides = len(rings[0])
        ids = [[self.point(at, weights(at)) for at in ring] for ring in rings]
        for i in range(len(rings) - 1):
            v, w = length[i] / length[-1], length[i + 1] / length[-1]
            for k in range(sides):
                n = (k + 1) % sides
                self.faces.append((ids[i][k], ids[i][n], ids[i + 1][n], ids[i + 1][k]))
                a, b = k / sides, (k + 1) / sides
                self.places.append([place(a, v), place(b, v), place(b, w), place(a, w)])
        for close, ring, v in ((closed[0], 0, 0.0), (closed[1], -1, 1.0)):
            if close:
                self.faces.append(tuple(ids[ring]))
                self.places.append([place((k + 0.5) / sides, v) for k in range(sides)])


def oval(middle, along, wide, deep, sides):
    """A ring around the direction `along`, which starts at the back."""
    side = FRONT.cross(along).normalized()
    ring = []
    for k in range(sides):
        turn = math.tau * k / sides - math.pi
        ring.append(
            Vector(middle) + FRONT * deep * math.cos(turn) + side * wide * math.sin(turn)
        )
    return ring


def split(value, joints):
    """Weights along a chain of bones: the first bone, then pairs of where the
    next bone begins and that bone. They mix 4 cm around each joint."""
    weights = {joints[0]: 1.0}
    for at, bone in joints[1:]:
        share = min(max((value - at) / 0.08 + 0.5, 0), 1)
        weights = {name: w * (1 - share) for name, w in weights.items()}
        weights[bone] = share
    return {name: w for name, w in weights.items() if w > 0}


def build():
    shape = Shape()
    up, down = Vector((0, 0, 1)), Vector((0, 0, -1))

    # Height, half the width, half the depth, and how far to the front.
    torso = [
        (1.515, 0.062, 0.062, 0.0),
        (1.475, 0.128, 0.080, 0.0),
        (1.43, 0.194, 0.098, 0.0),
        (1.34, 0.186, 0.124, 0.008),
        (1.22, 0.172, 0.118, 0.008),
        (1.08, 0.152, 0.102, 0.0),
        (0.98, 0.166, 0.110, 0.0),
        (0.90, 0.178, 0.118, -0.006),
        (0.83, 0.130, 0.104, -0.006),
        (0.79, 0.050, 0.060, 0.0),
    ]
    chain = ["pelvis", (1.03, "spine"), (1.2, "chest")]
    shape.loft(
        "torso",
        [oval((0, -f, z), up, w, d, 10) for z, w, d, f in torso],
        lambda at: split(at.z, chain),
    )
    head = [
        (1.80, 0.030, 0.045, -0.005),
        (1.785, 0.055, 0.078, -0.005),
        (1.745, 0.078, 0.104, 0.0),
        (1.69, 0.082, 0.108, 0.002),
        (1.635, 0.076, 0.100, 0.006),
        (1.59, 0.062, 0.084, 0.018),
        (1.565, 0.050, 0.062, 0.014),
        (1.53, 0.052, 0.056, -0.004),
        (1.46, 0.056, 0.060, 0.0),
    ]
    shape.loft(
        "head",
        [oval((0, -f, z), up, w, d, 10) for z, w, d, f in head],
        lambda at: split(at.z, ["neck", (1.55, "head")]),
    )
    nose = [(0, -0.102, 1.655), (-0.014, -0.099, 1.612), (0.014, -0.099, 1.612)]
    tip = (0, -0.132, 1.617)
    left, top, right, bottom = PARTS["nose"]
    skin = ((left + right) / 1024, 1 - (top + bottom) / 1024 - 0.05)
    ids = [shape.point(at, {"head": 1.0}) for at in (*nose, tip)]
    for face in ((0, 1, 3), (0, 3, 2), (1, 2, 3), (0, 2, 1)):
        shape.faces.append(tuple(ids[i] for i in face))
        shape.places.append([skin] * 3)

    for name, side in SIDES.items():
        mirror = Matrix.Diagonal((side, 1, 1))

        def ring(points):
            return [mirror @ at for at in points]

        leg = [
            (0.885, 0.070, 0.085, 0.0),
            (0.80, 0.084, 0.098, 0.0),
            (0.66, 0.076, 0.088, 0.004),
            (0.53, 0.062, 0.070, 0.008),
            (0.48, 0.060, 0.069, 0.010),
            (0.43, 0.058, 0.066, 0.004),
            (0.33, 0.060, 0.070, -0.010),
            (0.22, 0.052, 0.058, -0.004),
        ]
        chain = [f"shin.{name}", (0.48, f"thigh.{name}")]
        shape.loft(
            "leg",
            [ring(oval((HIP.x, -f, z), up, w, d, 8)) for z, w, d, f in leg],
            lambda at, chain=chain: split(at.z, chain),
        )
        boot = [
            (0.27, 0.050, 0.056, 0.0),
            (0.265, 0.062, 0.068, 0.0),
            (0.15, 0.052, 0.058, 0.0),
            (0.05, 0.044, 0.056, 0.0),
        ]
        chain = [f"foot.{name}", (0.11, f"shin.{name}")]
        shape.loft(
            "boot",
            [ring(oval((HIP.x, -f, z), up, w, d, 8)) for z, w, d, f in boot],
            lambda at, chain=chain: split(at.z, chain),
        )
        # How far to the front, half the width, and the height.
        foot = [
            (-0.080, 0.030, 0.060),
            (-0.062, 0.043, 0.090),
            (0.030, 0.046, 0.105),
            (0.110, 0.054, 0.070),
            (0.165, 0.048, 0.055),
            (0.195, 0.030, 0.035),
        ]
        outline = [(-1, 0), (-1, 0.35), (-0.6, 1), (0.6, 1), (1, 0.35), (1, 0)]
        chain = [f"foot.{name}", (0.11, f"toe.{name}")]
        shape.loft(
            "foot",
            [ring([Vector((HIP.x + x * w, -y, z * h)) for x, z in outline]) for y, w, h in foot],
            lambda at, chain=chain: split(-at.y, chain),
        )

        def along(rings, sides):
            return [ring(oval(SHOULDER + ARM * t, -ARM, w, d, sides)) for t, w, d in rings]

        def on_arm(at, joints):
            return split((mirror @ at - SHOULDER).dot(ARM), joints)

        sleeve = [
            (-0.055, 0.030, 0.045),
            (-0.015, 0.046, 0.066),
            (0.07, 0.062, 0.070),
            (0.18, 0.055, 0.060),
            (0.25, 0.050, 0.055),
            (0.29, 0.049, 0.054),
            (0.33, 0.049, 0.053),
            (0.43, 0.044, 0.048),
            (0.545, 0.038, 0.042),
        ]
        joints = [f"shoulder.{name}", (0.0, f"upper_arm.{name}"), (0.29, f"forearm.{name}")]
        shape.loft(
            "arm", along(sleeve, 8), lambda at, joints=joints: on_arm(at, joints)
        )
        glove = [
            (0.52, 0.026, 0.030),
            (0.56, 0.026, 0.034),
            (0.61, 0.024, 0.046),
            (0.66, 0.021, 0.045),
            (0.71, 0.017, 0.040),
            (0.735, 0.009, 0.026),
        ]
        joints = [f"forearm.{name}", (0.55, f"hand.{name}")]
        shape.loft(
            "hand", along(glove, 6), lambda at, joints=joints: on_arm(at, joints)
        )
        thumb = [(0.575, 0.030, 0.013), (0.62, 0.052, 0.012), (0.66, 0.062, 0.007)]
        rings = []
        for t, forward, radius in thumb:
            middle = SHOULDER + ARM * t + FRONT * forward
            rings.append(ring(oval(middle, -ARM, radius, radius, 4)))
        shape.loft("hand", rings, lambda at, name=name: {f"hand.{name}": 1.0})
    return shape


def add(name, data):
    thing = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(thing)
    return thing


def make_mesh(rig, picture):
    shape = build()
    mesh = bpy.data.meshes.new("Player")
    mesh.from_pydata(shape.points, [], shape.faces)
    layer = mesh.uv_layers.new(name="UVMap")
    for polygon, places in zip(mesh.polygons, shape.places):
        for loop, place in zip(polygon.loop_indices, places):
            layer.data[loop].uv = place
    edit = bmesh.new()
    edit.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(edit, faces=edit.faces)
    bmesh.ops.triangulate(edit, faces=edit.faces)
    edit.to_mesh(mesh)
    edit.free()
    mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
    mesh.set_sharp_from_angle(angle=math.radians(65))

    material = bpy.data.materials.new("player")
    material.use_nodes = True
    nodes = material.node_tree.nodes
    surface = nodes["Principled BSDF"]
    surface.inputs["Roughness"].default_value = 1
    image = nodes.new("ShaderNodeTexImage")
    image.image = bpy.data.images.load(picture)
    image.image.name = "player"
    image.image.pack()
    image.image.filepath = ""
    material.node_tree.links.new(image.outputs["Color"], surface.inputs["Base Color"])
    mesh.materials.append(material)

    body = add("Player", mesh)
    body.parent = rig
    for i, weights in enumerate(shape.weights):
        for bone, weight in weights.items():
            group = body.vertex_groups.get(bone) or body.vertex_groups.new(name=bone)
            group.add([i], weight, "REPLACE")
    body.modifiers.new("Armature", "ARMATURE").object = rig
    return body


# ---------------------------------------------------------------- Skeleton


def make_rig():
    armature = bpy.data.armatures.new("Skeleton")
    rig = add("Skeleton", armature)
    rig.show_in_front = True
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")

    def bone(name, head, tail, parent=None, deform=True, x_axis=(1, 0, 0)):
        new = armature.edit_bones.new(name)
        new.head, new.tail, new.use_deform = head, tail, deform
        # Every bone bends around its X axis.
        new.align_roll(Vector(x_axis).cross(new.tail - new.head))
        if parent:
            new.parent = armature.edit_bones[parent]

    bone("root", (0, 0, 0), (0, 0, 0.1))
    spine = [("pelvis", 0.95), ("spine", 1.03), ("chest", 1.2), ("neck", 1.47), ("head", 1.56)]
    parent = "root"
    for (name, low), high in zip(spine, [z for _, z in spine[1:]] + [1.8]):
        bone(name, (0, 0, low), (0, 0, high), parent)
        parent = name
    for name, side in SIDES.items():
        mirror = Matrix.Diagonal((side, 1, 1))
        arm = [SHOULDER + ARM * t for t in (0, UPPER_ARM, UPPER_ARM + FOREARM, 0.73)]
        bend = mirror @ ARM.cross(FRONT) * -side
        bone(f"shoulder.{name}", mirror @ Vector((0.03, 0, 1.43)), mirror @ arm[0], "chest")
        parent = f"shoulder.{name}"
        for part, a, b in zip(("upper_arm", "forearm", "hand"), arm, arm[1:]):
            bone(f"{part}.{name}", mirror @ a, mirror @ b, parent, x_axis=bend)
            parent = f"{part}.{name}"
        leg = [HIP, (HIP.x, -0.01, 0.48), ANKLE, (HIP.x, -0.11, 0.02), (HIP.x, -0.19, 0.02)]
        leg = [mirror @ Vector(at) for at in leg]
        parent = "pelvis"
        for part, a, b in zip(("thigh", "shin", "foot", "toe"), leg, leg[1:]):
            bone(f"{part}.{name}", a, b, parent)
            parent = f"{part}.{name}"
        # Move these to pose a leg. They are left out of player.glb.
        bone(f"foot_control.{name}", leg[2], leg[3], deform=False)
        knee = leg[1] + FRONT * 0.5
        bone(f"knee_control.{name}", knee, knee + FRONT * 0.08, deform=False)

    bpy.ops.object.mode_set(mode="POSE")
    for name in SIDES:
        bend = rig.pose.bones[f"shin.{name}"].constraints.new("IK")
        bend.target, bend.subtarget = rig, f"foot_control.{name}"
        bend.pole_target, bend.pole_subtarget = rig, f"knee_control.{name}"
        bend.chain_count, bend.iterations = 2, 200
        bend.pole_angle = straight_pole(rig, bend, f"shin.{name}")
        turn = rig.pose.bones[f"foot.{name}"].constraints.new("COPY_ROTATION")
        turn.target, turn.subtarget = rig, f"foot_control.{name}"
    for posed in rig.pose.bones:
        posed.rotation_mode = "QUATERNION"
    bpy.ops.object.mode_set(mode="OBJECT")
    return rig


def straight_pole(rig, constraint, bone):
    """The angle at which the control leaves the resting leg as it is."""

    def away(angle):
        constraint.pole_angle = angle
        bpy.context.view_layer.update()
        rest = rig.data.bones[bone].matrix_local.to_3x3()
        return (rig.pose.bones[bone].matrix.to_3x3() @ rest.inverted()).to_quaternion().angle

    return min((math.radians(a) for a in (-90, 0, 90, 180)), key=away)


# ---------------------------------------------------------------- Poses

# A pose is a dictionary of lists of numbers, so that poses can be mixed:
#   pelvis        how far it is moved, and turned in degrees
#   spine ... toe.R   how far they are turned from their parent, in degrees
#   arm.L         from the shoulder to the wrist, as if the chest was upright.
#                 X points away from the body on both sides.
#   elbow.L       the direction in which the elbow points, in the same way
#   knees         how far they point outwards, compared with forwards
#   foot.L        ankle: away from the middle, Y, Z; and turned in degrees
# Turning around X by a positive angle leans forward and points toes down.

STAND = {
    "knees": [0.18],
    "pelvis": [0, 0, -0.012, 0, 0, 0],
    "spine": [1, 0, 0],
    "chest": [2, 0, 0],
    "neck": [4, 0, 0],
    "head": [-6, 0, 0],
}
for _side in SIDES:
    STAND |= {
        f"arm.{_side}": [0.075, -0.06, -0.525],
        f"elbow.{_side}": [0.5, 1, 0],
        f"hand.{_side}": [0, 0, 0],
        f"foot.{_side}": [0.115, 0, 0.09, 0, 0, 10],
        f"toe.{_side}": [0, 0, 0],
    }


def mix(a, b, share):
    return {k: [x + (y - x) * share for x, y in zip(a[k], b[k])] for k in a}


def ease(x):
    return x * x * (3 - 2 * x)


def wave(phase, late=0.0):
    return math.sin(math.tau * (phase - late))


def curve(keys, at):
    """A smooth curve through pairs of time and numbers."""
    i = max(k for k in range(len(keys) - 1) if keys[k][0] <= at)
    (t0, a), (t1, b) = keys[i], keys[i + 1]

    def slope(k, n):
        low, high = max(k - 1, 0), min(k + 1, len(keys) - 1)
        return (keys[high][1][n] - keys[low][1][n]) / (keys[high][0] - keys[low][0])

    x, span = (at - t0) / (t1 - t0), t1 - t0
    return [
        (2 * x**3 - 3 * x**2 + 1) * p
        + (x**3 - 2 * x**2 + x) * span * slope(i, n)
        + (3 * x**2 - 2 * x**3) * q
        + (x**3 - x**2) * span * slope(i + 1, n)
        for n, (p, q) in enumerate(zip(a, b))
    ]


def on_ground(x, y, pitch, yaw=6):
    """A foot that stands on its toes or its heel, and those toes. `y` is where
    the ankle would be if it was flat."""
    pivot = Vector((0, -0.11, -0.07)) if pitch > 0 else Vector((0, 0.07, -0.09))
    ankle = pivot - Matrix.Rotation(math.radians(pitch), 3, "X") @ pivot
    at = [x, y + ankle.y, ANKLE.z + ankle.z]
    return at + [pitch, 0, yaw], [-max(pitch, 0), 0, 0]


def stand(**changes):
    return STAND | {k.replace("_L", ".L").replace("_R", ".R"): v for k, v in changes.items()}


def idle(t):
    breath = wave(t)
    pose = stand(
        pelvis=[0.006 * wave(t, 0.1), 0, -0.014 + 0.002 * breath, 0, 0, 0],
        spine=[1.5 - 0.6 * breath, 0, 0],
        chest=[2.5 - 1.6 * breath, 0, 0],
        neck=[4 + 0.6 * breath, 0, 0],
        head=[-7 + 1.4 * breath, 0, 1.5 * wave(t, 0.3)],
        foot_L=[0.12, -0.05, 0.09, 0, 0, 12],
        foot_R=[0.12, 0.05, 0.09, 0, 0, 16],
    )
    for side in SIDES:
        pose[f"arm.{side}"] = [0.08, -0.07, -0.52 + 0.006 * breath]
    return pose


def walk(t):
    pose = stand(
        pelvis=[0.018 * wave(t, 0.05), 0, -0.036 - 0.018 * math.cos(2 * math.tau * t), 2, 0, 0],
        spine=[2, 0, 0],
        chest=[2, 0, 7 * math.cos(math.tau * t)],
        neck=[2, 0, -3 * math.cos(math.tau * t)],
        head=[-6, 0, -3 * math.cos(math.tau * t)],
    )
    pose["pelvis"][5] = -5 * math.cos(math.tau * t)
    for side, phase in (("L", t % 1), ("R", (t + 0.5) % 1)):
        if phase < WALK_DUTY:
            s = phase / WALK_DUTY
            pitch = curve([(0, [-18]), (0.18, [0]), (0.55, [0]), (1, [38])], s)[0]
            if 0.18 <= s <= 0.55:
                pitch = 0
            foot, toe = on_ground(0.085, -0.33 + 0.72 * s, pitch)
        else:
            s = (phase - WALK_DUTY) / (1 - WALK_DUTY)
            start, end = on_ground(0.085, 0.39, 38), on_ground(0.085, -0.33, -18)
            foot = [a + (b - a) * ease(s) for a, b in zip(start[0], end[0])]
            foot[2] += 0.05 * math.sin(math.pi * s)
            toe = [a * (1 - ease(min(s * 2, 1))) for a in start[1]]
        pose[f"foot.{side}"], pose[f"toe.{side}"] = foot, toe
        # An arm swings against the leg on its side.
        swing = -math.cos(math.tau * phase)
        pose[f"arm.{side}"] = [0.07, -0.08 - 0.2 * swing, -0.49 + 0.03 * swing]
    return pose


def run(t):
    pose = stand(
        pelvis=[0, 0, -0.055 + 0.03 * math.cos(2 * math.tau * (t - 0.33)), 10, 0, 0],
        spine=[5, 0, 0],
        chest=[5, 0, 16 * math.cos(math.tau * (t - 0.05))],
        neck=[-4, 0, -7 * math.cos(math.tau * (t - 0.05))],
        head=[-12, 0, -4 * math.cos(math.tau * (t - 0.05))],
    )
    pose["pelvis"][5] = -8 * math.cos(math.tau * (t - 0.05))
    for side, phase in (("L", t % 1), ("R", (t + 0.5) % 1)):
        if phase < RUN_DUTY:
            s = phase / RUN_DUTY
            foot, toe = on_ground(0.07, -0.33 + 0.813 * s, 4 + 51 * s * s, 3)
        else:
            s = (phase - RUN_DUTY) / (1 - RUN_DUTY)
            start, end = on_ground(0.07, 0.483, 55, 3), on_ground(0.07, -0.33, 4, 3)
            way = [
                (0, start[0]),
                (0.28, [0.075, 0.46, 0.50, 95, 0, 3]),
                (0.55, [0.08, 0.02, 0.44, 55, 0, 3]),
                (0.8, [0.08, -0.40, 0.32, 5, 0, 3]),
                (1, end[0]),
            ]
            foot, toe = curve(way, s), [-55 * (1 - min(s * 4, 1)), 0, 0]
        pose[f"foot.{side}"], pose[f"toe.{side}"] = foot, toe
        swing = -math.cos(math.tau * (phase - 0.05))
        pose[f"arm.{side}"] = [
            0.05 - 0.05 * max(swing, 0),
            -0.13 - 0.27 * swing,
            -0.28 + 0.13 * swing,
        ]
    return pose


def crouched(**changes):
    pose = stand(
        pelvis=[0, 0.20, -0.60, 30, 0, 0],
        spine=[27, 0, 0],
        chest=[23, 0, 0],
        neck=[-28, 0, 0],
        head=[-42, 0, 0],
    )
    for side in SIDES:
        # The chest leans so far that its Z axis points to the front.
        pose[f"arm.{side}"] = [0.02, -0.20, 0.20]
        pose[f"elbow.{side}"] = [0.6, -0.9, -0.5]
    pose["knees"] = [0.7]
    return pose | changes


def crouch_idle(t):
    breath = wave(t)
    pose = crouched(chest=[23 - 1.2 * breath, 0, 0], head=[-42 + 1.2 * breath, 0, 0])
    pose["foot.L"], pose["toe.L"] = on_ground(0.14, -0.10, 0, 14)
    pose["foot.R"], pose["toe.R"] = on_ground(0.14, 0.20, 40, 16)
    return pose


def crouch_walk(t):
    pose = crouched(chest=[23, 0, 6 * math.cos(math.tau * t)])
    pose["pelvis"] = [0.02 * wave(t), 0.22, -0.59 - 0.008 * math.cos(2 * math.tau * t), 30, 0, 0]
    pose["pelvis"][5] = -8 * math.cos(math.tau * t)
    for side, phase in (("L", t % 1), ("R", (t + 0.5) % 1)):
        if phase < 0.5:
            s = phase / 0.5
            foot, toe = on_ground(0.13, -0.46 + 0.812 * s, 40 * s * s, 14)
        else:
            s = (phase - 0.5) / 0.5
            start, end = on_ground(0.13, 0.352, 40, 14), on_ground(0.13, -0.46, 0, 14)
            foot = [a + (b - a) * ease(s) for a, b in zip(start[0], end[0])]
            foot[2] += 0.07 * math.sin(math.pi * s)
            toe = [a * (1 - ease(min(s * 2, 1))) for a in start[1]]
        pose[f"foot.{side}"], pose[f"toe.{side}"] = foot, toe
        swing = -math.cos(math.tau * phase)
        pose[f"arm.{side}"] = [0.02, -0.20, 0.20 + 0.05 * swing]
    return pose


def climb(t):
    pose = stand(
        pelvis=[0.025 * wave(t, 0.25), 0.08, -0.13, 6, 0, 0],
        spine=[2, 0, 0],
        chest=[2, 0, 0],
        neck=[-6, 0, 0],
        head=[-14, 0, 0],
    )

    def travel(phase):
        """From the highest place, 1, down with the ladder and up again."""
        return 1 - 2 * phase if phase < 0.5 else ease(2 * phase - 1)

    for side, phase in (("L", t % 1), ("R", (t + 0.5) % 1)):
        away = 0.06 * math.sin(math.pi * max(2 * phase - 1, 0))
        # Hands and feet take turns, so that they are never level together.
        turn = (phase + 0.25) % 1
        height = travel(turn)
        reach = 0.05 * math.sin(math.pi * max(2 * turn - 1, 0))
        pose[f"foot.{side}"] = [0.12, -0.17 + away, 0.12 + 0.5 * travel(phase), 0, 0, 8]
        pose[f"arm.{side}"] = [0.0, -0.33 + reach, -0.19 + 0.5 * height]
        pose[f"elbow.{side}"] = [0.9, 0.3, -1]
        pose[f"hand.{side}"] = [-25, 0, 0]
    return pose


def keyed(keys):
    """Goes from pose to pose, and rests at none of them on the way."""
    names = list(keys[0][1])
    flat = [(at, [x for name in names for x in pose[name]]) for at, pose in keys]

    def animation(t):
        numbers = iter(curve(flat, t))
        return {name: [next(numbers) for _ in keys[0][1][name]] for name in names}

    return animation


def legs(left, right):
    pose = {}
    for side, (foot, toe) in (("L", left), ("R", right)):
        pose[f"foot.{side}"], pose[f"toe.{side}"] = foot, [toe, 0, 0]
    return pose


def arms(at, elbow=(0.6, 1, 0), hand=(0, 0, 0)):
    pose = {}
    for side in SIDES:
        pose |= {f"arm.{side}": list(at), f"elbow.{side}": list(elbow), f"hand.{side}": list(hand)}
    return pose


PUSH = (
    stand(pelvis=[0, 0, 0.0, 8, 0, 0], chest=[4, 0, 0], head=[-14, 0, 0])
    | legs(([0.10, -0.06, 0.15, 25, 0, 6], -10), ([0.10, 0.20, 0.19, 50, 0, 6], -20))
    | arms((0.14, -0.10, -0.47))
)
TUCK = (
    stand(pelvis=[0, 0.02, 0.0, 12, 0, 0], chest=[6, 0, 0], head=[-14, 0, 0])
    | legs(([0.12, -0.22, 0.42, 20, 0, 6], 0), ([0.12, 0.16, 0.33, 55, 0, 6], -5))
    | arms((0.30, -0.24, -0.18), (0.4, 1, -0.6))
)
REACH = (
    stand(pelvis=[0, 0.03, -0.05, 10, 0, 0], chest=[5, 0, 0], head=[-8, 0, 0])
    | legs(([0.12, -0.12, 0.12, 8, 0, 8], 0), ([0.12, 0.08, 0.135, 14, 0, 8], 0))
    | arms((0.28, -0.16, -0.32), (0.4, 1, -0.4))
)
HIT = (
    stand(pelvis=[0, 0.05, -0.05, -10, 0, 0], spine=[-6, 0, 0], chest=[-10, 0, 8], head=[14, 0, 0])
    | legs(([0.12, -0.05, 0.09, 0, 0, 12], 0), ([0.12, 0.05, 0.09, 0, 0, 16], 0))
    | arms((0.26, -0.26, -0.30))
)
BUCKLE = (
    stand(pelvis=[0, 0.26, -0.44, -28, 0, 0], spine=[4, 0, 0], chest=[6, 0, 6], head=[18, 0, 0])
    | legs(([0.13, -0.08, 0.09, 0, 0, 14], 0), ([0.13, 0.02, 0.09, 0, 0, 18], 0))
    | arms((0.36, -0.30, -0.10), (0.4, 1, -0.6))
)
LAND = (
    stand(pelvis=[0, 0.36, -0.80, -80, 0, 0], spine=[-2, 0, 0], chest=[-4, 0, 0], head=[12, 0, 0])
    | legs(([0.17, -0.22, 0.12, -22, 0, 18], 0), ([0.15, -0.30, 0.16, -30, 0, 14], 0))
    | arms((0.44, -0.16, 0.08), (0.2, 1, -0.6))
)
LIE = (
    stand(pelvis=[0, 0.36, -0.815, -90, 0, 0], spine=[0, 0, 0], chest=[0, 0, 0], neck=[0, 0, 0], head=[-2, 0, 24])
    | legs(([0.24, -0.34, 0.095, -62, 0, 34], 0), ([0.17, -0.12, 0.092, -8, 0, 24], 0))
    | arms((0.46, 0.045, -0.16), (0.2, 0.2, -1))
)

jump = keyed([(0, PUSH), (0.5, TUCK), (1, REACH)])
death = keyed([(0, idle(0)), (0.14, HIT), (0.38, BUCKLE), (0.66, LAND), (0.8, LIE), (1, LIE)])

WALK_DUTY, RUN_DUTY = 0.6, 1 / 6

# The pose at each time from 0 to 1, how many frames it takes, whether it
# repeats, and every how many frames there is a key.
ANIMATIONS = {
    "idle": (idle, 90, True, 5),
    "walk": (walk, 27, True, 1),
    "run": (run, 18, True, 1),
    "crouch_idle": (crouch_idle, 90, True, 5),
    "crouch_walk": (crouch_walk, 18, True, 1),
    "jump": (jump, 20, False, 2),
    "climb": (climb, 18, True, 1),
    "death": (death, 42, False, 2),
}


def turned(degrees):
    return Euler([math.radians(a) for a in degrees]).to_matrix()


def frame_of(along, hinge):
    return Matrix((along, hinge, along.cross(hinge))).transposed()


def bend_arm(pose, side):
    """How far both parts of an arm turn from where they rest."""
    mirror = Matrix.Diagonal((SIDES[side], 1, 1))
    target, hint = Vector(pose[f"arm.{side}"]), Vector(pose[f"elbow.{side}"])
    length = min(target.length, UPPER_ARM + FOREARM - 0.002)
    ahead = target.normalized()
    hint = (hint - ahead * hint.dot(ahead)).normalized()
    along = (length**2 + UPPER_ARM**2 - FOREARM**2) / (2 * length)
    elbow = ahead * along + hint * math.sqrt(max(UPPER_ARM**2 - along**2, 0))
    upper, fore = elbow.normalized(), (ahead * length - elbow).normalized()
    hinge = upper.cross(fore).normalized()
    rest = frame_of(ARM, ARM.cross(FRONT)).inverted()
    first = mirror @ frame_of(upper, hinge) @ rest @ mirror
    both = mirror @ frame_of(fore, hinge) @ rest @ mirror
    return first, first.inverted() @ both


def apply(rig, pose):
    turns, places = {}, {}
    for name in ("spine", "chest", "neck", "head"):
        turns[name] = turned(pose[name])
    pelvis = turned(pose["pelvis"][3:])
    rest = Vector((0, 0, 0.95))
    places["pelvis"] = Matrix.Translation(rest + Vector(pose["pelvis"][:3])) @ pelvis.to_4x4()
    for side, sign in SIDES.items():
        turns[f"upper_arm.{side}"], turns[f"forearm.{side}"] = bend_arm(pose, side)
        x, y, z = pose[f"hand.{side}"]
        turns[f"hand.{side}"] = turned((x, y * sign, z * sign))
        turns[f"toe.{side}"] = turned(pose[f"toe.{side}"])
        x, y, z, pitch, roll, yaw = pose[f"foot.{side}"]
        ankle = Vector((x * sign, y, z))
        turn = turned((pitch, roll * sign, 0))
        turn = turned((0, 0, yaw * sign)) @ turn
        places[f"foot_control.{side}"] = Matrix.Translation(ankle) @ turn.to_4x4()
        hip = Vector((HIP.x * sign, 0, HIP.z)) - rest
        hip = rest + Vector(pose["pelvis"][:3]) + pelvis @ hip
        # Knees bend towards the front of the pelvis, and up if the leg goes there.
        way = pelvis @ Vector((pose["knees"][0] * sign, -1, 0.35))
        leg = (ankle - hip).normalized()
        way = (way - leg * way.dot(leg)).normalized()
        places[f"knee_control.{side}"] = Matrix.Translation((hip + ankle) / 2 + way * 0.6)
    for name, turn in turns.items():
        rest = rig.data.bones[name].matrix_local.to_3x3()
        rig.pose.bones[name].matrix_basis = (rest.inverted() @ turn @ rest).to_4x4()
    for name, place in places.items():
        rest = rig.data.bones[name].matrix_local
        turn = place.to_3x3().to_4x4() @ rest.to_3x3().to_4x4()
        target = Matrix.Translation(place.translation) @ turn
        rig.pose.bones[name].matrix_basis = rest.inverted() @ target
    return list(turns), list(places)


def animate(rig):
    rig.animation_data_create()
    for name, (pose_at, frames, repeats, step) in ANIMATIONS.items():
        action = bpy.data.actions.new(name)
        action.use_fake_user = True
        rig.animation_data.action = action
        before = {}
        for frame in range(0, frames + 1, step):
            t = frame / frames
            turning, moving = apply(rig, pose_at(0 if repeats and frame == frames else t))
            for bone in turning + moving:
                posed = rig.pose.bones[bone]
                # The shorter way between two keys.
                now = posed.rotation_quaternion
                if bone in before and before[bone].dot(now) < 0:
                    posed.rotation_quaternion = -now
                before[bone] = posed.rotation_quaternion.copy()
                posed.keyframe_insert("rotation_quaternion", frame=frame + 1)
                if bone in moving:
                    posed.keyframe_insert("location", frame=frame + 1)
        action.use_frame_range = True
        action.frame_start, action.frame_end = 1, frames + 1
        action.use_cyclic = repeats
    rig.animation_data.action = bpy.data.actions["idle"]


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps, scene.frame_start, scene.frame_end = FPS, 1, 91
    picture = os.path.join(bpy.app.tempdir, "player.png")
    paint(picture)
    rig = make_rig()
    make_mesh(rig, picture)
    animate(rig)
    scene.frame_set(1)
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(FOLDER, "player.blend"), compress=True)
    bpy.ops.export_scene.gltf(
        filepath=os.path.join(FOLDER, "player.glb"),
        export_format="GLB",
        export_animation_mode="ACTIONS",
        export_def_bones=True,
        export_force_sampling=True,
    )


if __name__ == "__main__":
    main()
