# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""What the scripts of the props of Last Train share: a model made of boxes, tubes and turned
shapes, with its paint as colors of points. No picture is needed.

    from parts import Model
    new = Model("lever")
    new.box((-0.1, -0.1, 0), (0.1, 0.1, 1), STEEL)
    new.save()          # writes lever.blend beside this file

`save` wears the paint, and darkens the points that see little of the sky around them, which
gives the soft shadows where parts meet and near the floor. Colors are written as on a screen,
from 0 to 255. A `look` other than "paint" is a material of its own: one that glows, or glass.
"""

from math import cos, pi, sin, sqrt
from pathlib import Path

import bpy
from mathutils import Matrix, Vector, noise
from mathutils.bvhtree import BVHTree

MODELS = Path(__file__).resolve().parent

# The colors of the game. Orange and black is what moves, blue, yellow and red are the fuses,
# green is what works now, and warm yellow is a way for people.
STEEL = (92, 96, 100)
DARK = (44, 46, 50)
BLACK = (24, 24, 26)
ORANGE = (226, 112, 22)
PAINT = (148, 150, 138)
GREEN_PAINT = (74, 98, 84)
RUST = (104, 52, 26)
WOOD = (122, 88, 56)
RUBBER = (30, 30, 32)
CONCRETE = (128, 126, 120)
BRASS = (170, 130, 60)
BLUE = (90, 140, 255)
YELLOW = (255, 205, 60)
RED = (255, 70, 50)
GREEN = (60, 255, 100)
WARM = (255, 214, 140)


def linear(color):
    """From the numbers of a screen to those of Blender."""
    return tuple(((c / 255 + 0.055) / 1.055) ** 2.4 if c > 10 else c / 255 / 12.92 for c in color)


def darker(color, share=0.6):
    return tuple(c * share for c in color)


def mix(a, b, share):
    share = max(0.0, min(1.0, share))
    return tuple(x + (y - x) * share for x, y in zip(a, b))


class Model:
    def __init__(self, name):
        self.name = name
        self.points, self.colors, self.wears = [], [], []
        self.faces, self.looks, self.smooth = [], [], []
        self.materials = {"paint": {}}
        self.moves = [Matrix.Identity(4)]

    # Where the next parts go.

    def push(self, place=(0, 0, 0), turn=0.0, axis="Z"):
        """Parts that follow are moved to `place` and turned by `turn` degrees around `axis`."""
        move = Matrix.Translation(place) @ Matrix.Rotation(turn * pi / 180, 4, axis)
        self.moves.append(self.moves[-1] @ move)

    def pop(self):
        self.moves.pop()

    # Materials.

    def glow(self, name, color, strength=1.0, base=None):
        """A material that glows in `color`. 1 is as bright as a screen can show."""
        self.materials[name] = {"glow": color, "strength": strength, "base": base or darker(color, 0.5)}
        return name

    def glass(self, name, color, alpha=0.35):
        self.materials[name] = {"base": color, "alpha": alpha}
        return name

    # Shapes.

    def point(self, place, color, wear=1.0):
        self.points.append(tuple(self.moves[-1] @ Vector(place)))
        self.colors.append(color)
        self.wears.append(wear)
        return len(self.points) - 1

    def face(self, places, color, look="paint", wear=1.0):
        """A flat face. Seen from outside, its corners go around to the left."""
        self.faces.append([self.point(p, color, wear) for p in places])
        self.looks.append(look)
        self.smooth.append(False)

    def grid(self, corner, along, up, color, look="paint", cut=(1, 1), wear=1.0):
        """A rectangle of `cut` pieces, so that shade and wear can change along it."""
        corner, along, up = Vector(corner), Vector(along), Vector(up)
        first = len(self.points)
        for v in range(cut[1] + 1):
            for u in range(cut[0] + 1):
                self.point(corner + along * (u / cut[0]) + up * (v / cut[1]), color, wear)
        row = cut[0] + 1
        for v in range(cut[1]):
            for u in range(cut[0]):
                a = first + v * row + u
                self.faces.append([a, a + 1, a + row + 1, a + row])
                self.looks.append(look)
                self.smooth.append(False)

    def box(self, low, high, color, look="paint", cut=(1, 1, 1), wear=1.0, skip=""):
        """A box between two corners. `skip` names sides to leave out: "x" is the one at the
        low x, "X" the one at the high x."""
        (a, b, c), (d, e, f) = low, high
        x, y, z = (d - a, 0, 0), (0, e - b, 0), (0, 0, f - c)
        sides = {
            "y": ((a, b, c), x, z, (cut[0], cut[2])), "Y": ((d, e, c), (a - d, 0, 0), z, (cut[0], cut[2])),
            "X": ((d, b, c), y, z, (cut[1], cut[2])), "x": ((a, e, c), (0, b - e, 0), z, (cut[1], cut[2])),
            "Z": ((a, b, f), x, y, (cut[0], cut[1])), "z": ((a, e, c), x, (0, b - e, 0), (cut[0], cut[1])),
        }
        for side, (corner, along, up, pieces) in sides.items():
            if side not in skip:
                self.grid(corner, along, up, color, look, pieces, wear)

    def turned(self, start, end, outline, color, look="paint", sides=12, wear=1.0, part=1.0):
        """A shape turned on a lathe around the line from `start` towards `end`. The outline is
        a list of (radius, distance from the start), which goes from the axis outwards and then
        along the axis, so that the faces look outwards. `part` below 1 makes only a share of
        the circle."""
        start, axis = Vector(start), (Vector(end) - Vector(start)).normalized()
        side = axis.cross(Vector((0, 0, 1)))
        if side.length < 0.01:
            side = Vector((1, 0, 0)) if axis.z > 0 else Vector((-1, 0, 0))
        side.normalize()
        other = axis.cross(side)
        steps = sides if part == 1.0 else sides + 1

        def ring(radius, far):
            if radius == 0:
                return [self.point(start + axis * far, color, wear)] * steps
            return [self.point(start + axis * far + (side * cos(2 * pi * part * i / sides)
                                                     + other * sin(2 * pi * part * i / sides)) * radius,
                               color, wear) for i in range(steps)]
        for (r1, h1), (r2, h2) in zip(outline, outline[1:]):
            one, two = ring(r1, h1), ring(r2, h2)
            for i in range(sides):
                j = (i + 1) % steps
                corners = [one[i], one[j], two[j], two[i]]
                if r1 == 0:
                    corners = [one[i], two[j], two[i]]
                elif r2 == 0:
                    corners = [one[i], one[j], two[i]]
                self.faces.append(corners)
                self.looks.append(look)
                self.smooth.append(True)

    def tube(self, start, end, radius, color, look="paint", sides=10, wear=1.0, ends=True, radius_end=None):
        """A round bar from `start` to `end`."""
        far = (Vector(end) - Vector(start)).length
        last = radius if radius_end is None else radius_end
        outline = [(radius, 0), (last, far)]
        if ends:
            outline = [(0, 0)] + outline + [(0, far)]
        self.turned(start, end, outline, color, look, sides, wear)

    def ring(self, middle, axis, radius, thick, color, look="paint", sides=16, around=6, wear=1.0):
        """A ring such as the rim of a hand wheel, around `axis` through `middle`."""
        middle, axis = Vector(middle), Vector(axis).normalized()
        side = axis.cross(Vector((0, 0, 1)))
        if side.length < 0.01:
            side = Vector((1, 0, 0))
        side.normalize()
        other = axis.cross(side)
        rings = []
        for i in range(sides):
            out = side * cos(2 * pi * i / sides) + other * sin(2 * pi * i / sides)
            rings.append([self.point(middle + out * (radius + thick * cos(2 * pi * k / around))
                                     + axis * (thick * sin(2 * pi * k / around)), color, wear)
                          for k in range(around)])
        for i in range(sides):
            for k in range(around):
                a, b = rings[i], rings[(i + 1) % sides]
                self.faces.append([a[k], b[k], b[(k + 1) % around], a[(k + 1) % around]])
                self.looks.append(look)
                self.smooth.append(True)

    def pipe(self, path, radius, color, look="paint", sides=8, wear=1.0, ends=True):
        """A round bar that follows the points of `path`, such as a bent handle or a hook.
        `radius` can be a list with one number for each point."""
        path = [Vector(p) for p in path]
        radii = radius if isinstance(radius, (list, tuple)) else [radius] * len(path)
        side, rings = None, []
        for i, at in enumerate(path):
            along = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
            if side is None:
                side = along.cross(Vector((0, 0, 1)))
                if side.length < 0.01:
                    side = Vector((1, 0, 0))
            side = (side - along * side.dot(along)).normalized()
            other = along.cross(side)
            rings.append([self.point(at + (side * cos(2 * pi * k / sides) + other * sin(2 * pi * k / sides)) * radii[i],
                                     color, wear) for k in range(sides)])
        for a, b in zip(rings, rings[1:]):
            for k in range(sides):
                self.faces.append([a[k], a[(k + 1) % sides], b[(k + 1) % sides], b[k]])
                self.looks.append(look)
                self.smooth.append(True)
        if ends:
            self.faces.append([self.point(self.inverse(self.points[i]), color, wear) for i in reversed(rings[0])])
            self.faces.append([self.point(self.inverse(self.points[i]), color, wear) for i in rings[-1]])
            self.looks += [look, look]
            self.smooth += [False, False]

    def inverse(self, place):
        return self.moves[-1].inverted() @ Vector(place)

    def stripes(self, corner, along, up, width=0.12, colors=(ORANGE, BLACK), wear=1.0):
        """Slanted stripes on a rectangle, which say that something moves. Put it a few
        millimetres in front of the face behind it."""
        corner, along, up = Vector(corner), Vector(along), Vector(up)
        long, high = along.length, up.length
        count = int((long + high) / width) + 1
        for k in range(count):
            shape = [(k * width - high, 0), ((k + 1) * width - high, 0), ((k + 1) * width, high), (k * width, high)]
            for limit, keep in ((0, lambda x: x >= 0), (long, lambda x: x <= long)):
                cut = []
                for (x1, y1), (x2, y2) in zip(shape, shape[1:] + shape[:1]):
                    if keep(x1):
                        cut.append((x1, y1))
                    if keep(x1) != keep(x2):
                        share = (limit - x1) / (x2 - x1)
                        cut.append((limit, y1 + (y2 - y1) * share))
                shape = cut
            if len(shape) >= 3:
                self.face([corner + along * (x / long) + up * (y / high) for x, y in shape],
                          colors[k % len(colors)], wear=wear)

    # The finished model.

    def size(self):
        low = [min(p[i] for p in self.points) for i in range(3)]
        high = [max(p[i] for p in self.points) for i in range(3)]
        return low, high

    def triangles(self):
        return sum(len(face) - 2 for face in self.faces)

    def shade(self, reach, strength, floor):
        """How much of the sky each point sees within `reach` metres: the soft shadow."""
        solid = [face for face, look in zip(self.faces, self.looks) if "alpha" not in self.materials[look]]
        tree = BVHTree.FromPolygons([Vector(p) for p in self.points], solid)
        normals = [Vector() for _ in self.points]
        for face in self.faces:
            a, b, c = (Vector(self.points[i]) for i in face[:3])
            normal = (b - a).cross(c - a)
            if normal.length > 0:
                for i in face:
                    normals[i] += normal.normalized()
        rays = []
        for i in range(24):
            height = (i + 0.5) / 24
            wide, angle = sqrt(1 - height * height), i * 2.399963
            rays.append((wide * cos(angle), wide * sin(angle), height))
        light = []
        for place, normal in zip(self.points, normals):
            if normal.length == 0:
                light.append(1.0)
                continue
            normal.normalize()
            side = normal.cross(Vector((0, 0, 1)))
            if side.length < 0.01:
                side = Vector((1, 0, 0))
            side.normalize()
            other = normal.cross(side)
            start = Vector(place) + normal * 0.004
            dark = weight = 0.0
            for x, y, z in rays:
                ray = side * x + other * y + normal * z
                weight += z
                near = reach
                hit = tree.ray_cast(start, ray, reach)
                if hit[0] is not None:
                    near = hit[3]
                if floor is not None and ray.z < -0.01:
                    near = min(near, max(0.0, (start.z - floor)) / -ray.z)
                dark += z * (1 - near / reach)
            light.append(1 - strength * dark / weight)
        return light

    def save(self, reach=None, strength=0.75, floor=0.0, wear=1.0, rust=RUST, grain=2.5):
        """Writes NAME.blend. `floor` is the height of the ground that shades the model from
        below, or None for something that hangs. `wear` is how much rust and dirt it has."""
        low, high = self.size()
        if reach is None:
            reach = max(0.08, min(0.6, 0.25 * max(high[i] - low[i] for i in range(3))))
        light = self.shade(reach, strength, floor)
        bpy.ops.wm.read_factory_settings(use_empty=True)
        mesh = bpy.data.meshes.new(self.name)
        mesh.from_pydata(self.points, [], self.faces)
        names = list(self.materials)
        for name in names:
            about = self.materials[name]
            new = bpy.data.materials.new(name)
            new.use_nodes = True
            shader, tree = new.node_tree.nodes["Principled BSDF"], new.node_tree
            if name == "paint":
                color = tree.nodes.new("ShaderNodeVertexColor")
                color.layer_name = "Paint"
                tree.links.new(color.outputs["Color"], shader.inputs["Base Color"])
                shader.inputs["Roughness"].default_value = 0.8
            else:
                shader.inputs["Base Color"].default_value = (*linear(about["base"]), 1)
            if "glow" in about:
                shader.inputs["Emission Color"].default_value = (*linear(about["glow"]), 1)
                shader.inputs["Emission Strength"].default_value = about["strength"]
            if "alpha" in about:
                shader.inputs["Alpha"].default_value = about["alpha"]
                new.blend_method = "BLEND"
            mesh.materials.append(new)
        for face, look, smooth in zip(mesh.polygons, self.looks, self.smooth):
            face.material_index = names.index(look)
            face.use_smooth = smooth
        colors = mesh.color_attributes.new("Paint", "FLOAT_COLOR", "POINT")
        for i, place in enumerate(self.points):
            at = Vector(place)
            color = linear(self.colors[i])
            worn = self.wears[i] * wear
            if worn > 0:
                # Patches of rust, dirt that creeps up from the floor, and paint that is never even.
                patch = noise.noise(at * grain + Vector((7.3, 1.1, 4.2))) + 0.5 * noise.noise(at * grain * 3.1)
                color = mix(color, linear(rust), (patch - 0.28) * 2.2 * worn)
                if floor is not None:
                    color = mix(color, linear(darker(rust, 0.55)), (0.22 - (at.z - floor)) * 1.6 * worn)
                even = 1 + 0.14 * worn * noise.noise(at * grain * 6.0 + Vector((3.0, 9.0, 1.0)))
                color = tuple(c * even for c in color)
            colors.data[i].color = (*(c * light[i] for c in color), 1)
        obj = bpy.data.objects.new(self.name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        bpy.context.preferences.filepaths.save_version = 0
        bpy.ops.wm.save_as_mainfile(filepath=str(MODELS / f"{self.name}.blend"), compress=True)
        print(f"{self.name}: {self.triangles()} triangles, from {[round(n, 3) for n in low]} to {[round(n, 3) for n in high]}")
