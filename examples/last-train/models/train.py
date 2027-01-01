# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes the train of Last Train: engine.blend, wagon-flat.blend, wagon-open.blend,
container-blue.blend and container-rust.blend. Afterwards, import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/train.py

Each model has its origin in the middle of its footprint, at the top of the rails (the containers:
at their bottom), and its front is -Y. The parts are written as `f` (forward), `l` (to the left)
and `z` (up) in metres, and become x = l, y = -f at the end.

The map stops players with plain boxes, which are `unseen`: decks at 0.8 above the rails, the
engine's cab from f -3 to 0.4, its hood up to 1.75 and 0.85 to each side, the open wagon's sides
0.9 high. Change both together.

The colors come from one small picture per model, with a tile for each kind of paint, multiplied
with the colors of the points, which hold the soft shadows: darker in corners and below.
"""

from math import ceil, cos, pi, sin
from pathlib import Path
from random import Random

import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

models = Path(__file__).resolve().parent

# How many metres one tile of the picture covers.
TILE = 1.5


# --- The picture -------------------------------------------------------------------------------

def noise(rng, size, across, up):
    """Smooth random values from 0 to 1, with `across` and `up` cells."""
    grid = rng.random((up + 1, across + 1))
    ys, xs = np.linspace(0, up, size, endpoint=False), np.linspace(0, across, size, endpoint=False)
    y0, x0 = ys.astype(int), xs.astype(int)
    fy, fx = ys - y0, xs - x0
    fy, fx = (fy * fy * (3 - 2 * fy))[:, None], (fx * fx * (3 - 2 * fx))[None, :]
    a, b = grid[y0][:, x0], grid[y0][:, x0 + 1]
    c, d = grid[y0 + 1][:, x0], grid[y0 + 1][:, x0 + 1]
    return (a * (1 - fx) + b * fx) * (1 - fy) + (c * (1 - fx) + d * fx) * fy


def clouds(rng, size, cells):
    return sum(noise(rng, size, cells << n, cells << n) / (1 << n) for n in range(4)) / 1.875


def worn(rng, size, paint, below, chipped=0.6, streaks=0.35):
    """Faded paint with dirt that ran down, and chips that show what is below."""
    large, small = clouds(rng, size, 3), clouds(rng, size, 12)
    color = np.array(paint)[None, None, :] * (0.8 + 0.4 * large[..., None])
    color = color * (1 - streaks * np.clip(noise(rng, size, 48, 2) - 0.5, 0, 1) * 2)[..., None]
    fine = clouds(rng, size, 24)
    # More of them low down, where water stands and boots kick.
    low = np.linspace(0.05, -0.03, size)[:, None]
    chips = np.clip((fine * 0.45 + small * 0.35 + large * 0.2 + low - chipped) * 16, 0, 1)[..., None]
    under = np.array(below)[None, None, :] * (0.6 + 0.8 * noise(rng, size, 24, 24)[..., None])
    color = color * (1 - chips) + under * chips
    return np.clip(color * (0.95 + 0.1 * rng.random((size, size, 1))), 0, 1)


RUST = (0.33, 0.15, 0.07)


def orange(rng, size):
    return worn(rng, size, (0.80, 0.40, 0.11), RUST, 0.6)


def black(rng, size):
    return worn(rng, size, (0.10, 0.10, 0.11), (0.28, 0.17, 0.11), 0.66, 0.1)


def hazard(rng, size):
    """Diagonal stripes, four to a tile."""
    y, x = np.mgrid[0:size, 0:size]
    stripe = (((x + y) * 4 // size) % 2)[..., None]
    both = worn(rng, size, (0.88, 0.62, 0.10), RUST, 0.58) * stripe + black(rng, size) * (1 - stripe)
    return both


def frame(rng, size):
    """Grey steel with a row of rivets along its upper and lower edge."""
    color = worn(rng, size, (0.33, 0.34, 0.35), RUST, 0.6, 0.5)
    return rivets(color, size)


def rivets(color, size, rows=(0.1, 0.9)):
    y, x = np.mgrid[0:size, 0:size]
    step, radius = size / 12, size / 90
    for row in rows:
        away = np.hypot((x % step) - step / 2, y - row * size)
        color = color * (1 + 0.5 * (away < radius) * np.where(y > row * size, 1, -0.6))[..., None]
        color = color * (1 - 0.25 * ((away >= radius) & (away < radius * 1.8) & (y < row * size)))[..., None]
    return np.clip(color, 0, 1)


def green(rng, size):
    return worn(rng, size, (0.20, 0.27, 0.23), RUST, 0.56, 0.45)


def green_riveted(rng, size):
    return rivets(green(rng, size), size)


def rust(rng, size):
    large = clouds(rng, size, 6)[..., None]
    color = np.array(RUST) * (0.55 + 0.9 * large) + np.array((0.25, 0.1, 0.0)) * (rng.random((size, size, 1)) > 0.93)
    return np.clip(color, 0, 1)


def wood(paint):
    def tile(rng, size):
        """Weathered boards whose grain runs up the tile."""
        grain = noise(rng, size, 64, 3)[..., None]
        color = np.array(paint) * (0.7 + 0.5 * grain) * (0.85 + 0.3 * clouds(rng, size, 2)[..., None])
        knots = np.clip((clouds(rng, size, 10) - 0.68) * 10, 0, 1)[..., None]
        return np.clip(color * (1 - 0.6 * knots), 0, 1)
    return tile


def steel(rng, size):
    return worn(rng, size, (0.085, 0.085, 0.09), (0.26, 0.15, 0.09), 0.55, 0.0)


def corrugated(paint, chipped):
    def tile(rng, size):
        """Six ribs to a tile, light on one flank and dark on the other."""
        color = worn(rng, size, paint, RUST, chipped, 0.5)
        x = np.arange(size) * 6 * 2 * pi / size
        shade = 0.86 + 0.16 * np.sin(x) - 0.12 * (np.cos(x) < -0.8)
        return np.clip(color * shade[None, :, None], 0, 1)
    return tile


def plain(paint, chipped):
    return lambda rng, size: worn(rng, size, paint, RUST, chipped, 0.3)


def grille(rng, size):
    """Slats that lie across, twelve to a tile."""
    color = worn(rng, size, (0.62, 0.31, 0.09), RUST, 0.62)
    y = (np.arange(size) * 12 / size) % 1
    shade = np.where(y < 0.45, 0.25, 0.75 + 0.5 * y)
    return np.clip(color * shade[:, None, None], 0, 1)


def gauges(rng, size):
    """The driver's panel: three dials, and a row of switches and lamps."""
    color = worn(rng, size, (0.16, 0.17, 0.17), (0.4, 0.4, 0.38), 0.66, 0.1)
    y, x = np.mgrid[0:size, 0:size] / size
    for middle, turn in ((0.2, 2.2), (0.5, 0.9), (0.8, 1.6)):
        away = np.hypot(x - middle, y - 0.62)
        color[away < 0.13] = (0.05, 0.05, 0.05)
        color[away < 0.11] = (0.78, 0.76, 0.66)
        along = (x - middle) * cos(turn) + (y - 0.62) * sin(turn)
        beside = -(x - middle) * sin(turn) + (y - 0.62) * cos(turn)
        color[(along > 0) & (along < 0.09) & (abs(beside) < 0.012)] = (0.7, 0.08, 0.05)
    for n, lamp in enumerate(((0.8, 0.1, 0.05), (0.1, 0.1, 0.1), (0.85, 0.6, 0.1), (0.1, 0.1, 0.1), (0.2, 0.6, 0.2))):
        color[np.hypot(x - 0.14 - n * 0.18, y - 0.2) < 0.045] = lamp
    return color


def tread(rng, size):
    """Steel plate with a pattern of small bars, for decks."""
    color = worn(rng, size, (0.19, 0.20, 0.21), (0.2, 0.11, 0.07), 0.62, 0.0)
    y, x = np.mgrid[0:size, 0:size]
    step = size // 16
    bars = (((x + y) % step) < 2) & ((((x - y) // step) % 2) == 0) | (((x - y) % step) < 2) & ((((x + y) // step) % 2) == 1)
    return np.clip(color * (1 + 0.45 * bars)[..., None], 0, 1)


class Picture:
    """A square of square tiles. Each has a name, and says how faces lie on it: `world` puts each
    part of a face somewhere on the tile, `aligned` starts at its corner so that stripes go on,
    `fit-v` also stretches the height of the face over the tile, and `fit` the whole face."""

    def __init__(self, name, size, side, tiles, seed):
        self.name, self.size, self.side = name, size, side
        self.tiles = {}
        rng = np.random.default_rng(seed)
        each = size // side
        self.pixels = np.zeros((size, size, 3))
        for number, (tile, how, painter) in enumerate(tiles):
            column, row = number % side, number // side
            self.pixels[row * each:(row + 1) * each, column * each:(column + 1) * each] = painter(rng, each)
            self.tiles[tile] = (column, row, how)

    def place(self, tile, u, v):
        """Where the point `u v` of a tile, each from 0 to 1, is on the picture."""
        column, row, _ = self.tiles[tile]
        edge = 2 / self.size
        return ((column + u) / self.side * (1 - 2 * edge * self.side) + edge * (2 * column + 1),
                (row + v) / self.side * (1 - 2 * edge * self.side) + edge * (2 * row + 1))

    def image(self):
        picture = bpy.data.images.new(self.name, self.size, self.size)
        rgba = np.concatenate([self.pixels, np.ones((self.size, self.size, 1))], axis=2)
        picture.pixels.foreach_set(rgba.astype(np.float32).ravel())
        picture.pack()
        return picture


def vehicle_picture(name, size, seed):
    return Picture(name, size, 4, [
        ("orange", "world", orange), ("black", "world", black), ("hazard", "aligned", hazard), ("frame", "fit-v", frame),
        ("green", "world", green), ("rust", "world", rust), ("deck", "world", wood((0.34, 0.27, 0.20))), ("steel", "world", steel),
        ("sill", "fit-v", green_riveted), ("cream", "world", plain((0.55, 0.53, 0.44), 0.6)), ("yellow", "world", plain((0.78, 0.60, 0.10), 0.6)),
        ("grille", "aligned", grille), ("bench", "world", wood((0.47, 0.31, 0.16))), ("gauges", "fit", gauges),
        ("tread", "aligned", tread), ("dark-green", "world", plain((0.13, 0.17, 0.15), 0.58)),
    ], seed)


def container_picture(name, paint, chipped, seed):
    return Picture(name, 512, 2, [
        ("ribs", "aligned", corrugated(paint, chipped)), ("paint", "world", plain(paint, chipped)),
        ("steel", "world", steel), ("rust", "world", rust),
    ], seed)


# --- The shapes --------------------------------------------------------------------------------

F, L, Z = Vector((1, 0, 0)), Vector((0, 1, 0)), Vector((0, 0, 1))
# For each side of a box: its name, and on which axes its corner, its width and its height lie.
SIDES = {
    "top": ((0, 0, 1), F, L), "bottom": ((0, 1, 0), F, -L), "left": ((1, 1, 0), -F, Z),
    "right": ((0, 0, 0), F, Z), "front": ((1, 0, 0), L, Z), "back": ((0, 1, 0), -L, Z),
}


class Model:
    def __init__(self, picture, seed=1):
        self.picture, self.random = picture, Random(seed)
        self.points, self.faces, self.places, self.tints, self.lamps = [], [], [], [], []

    def polygon(self, corners, tile, places, tint=1.0):
        """A face with its corners against the clock, seen from outside."""
        first = len(self.points)
        self.points += [tuple(corner) for corner in corners]
        self.faces.append(tuple(range(first, first + len(corners))))
        self.places += [self.picture.place(tile, u, v) for u, v in places]
        self.tints += [tint if isinstance(tint, tuple) else (tint, tint, tint)] * len(corners)

    def face(self, corner, across, up, width, height, tile, cell=0.5, tint=1.0):
        """A flat face in small squares, so that shadows can fade across it."""
        how = self.picture.tiles[tile][2]

        def parts(size, fit):
            if fit:
                return [(0, size, 0, 1)]
            found, start = [], 0
            while start < size - 1e-6:
                end = min(size, start + TILE)
                share = (end - start) / TILE
                at = 0 if how != "world" else self.random.uniform(0, 1 - share)
                found.append((start, end, at, at + share))
                start = end
            return found

        corner = Vector(corner)
        for a0, a1, u0, u1 in parts(width, how == "fit"):
            for b0, b1, v0, v1 in parts(height, how in ("fit", "fit-v")):
                columns, rows = max(1, ceil((a1 - a0) / cell - 1e-6)), max(1, ceil((b1 - b0) / cell - 1e-6))
                for column in range(columns):
                    for row in range(rows):
                        shares = [(column / columns, row / rows), ((column + 1) / columns, row / rows),
                                  ((column + 1) / columns, (row + 1) / rows), (column / columns, (row + 1) / rows)]
                        self.polygon(
                            [corner + across * (a0 + (a1 - a0) * s) + up * (b0 + (b1 - b0) * t) for s, t in shares],
                            tile, [(u0 + (u1 - u0) * s, v0 + (v1 - v0) * t) for s, t in shares], tint)

    def box(self, f, l, z, tiles, skip="", cell=0.5, tint=1.0):
        """`tiles` is one name, or a name for each side, with `all` for the others."""
        low, size = (f[0], l[0], z[0]), (f[1] - f[0], l[1] - l[0], z[1] - z[0])
        for side, (corner, across, up) in SIDES.items():
            if side in skip.split():
                continue
            tile = tiles if isinstance(tiles, str) else tiles.get(side, tiles.get("all"))
            if tile is None:
                continue
            at = [low[n] + size[n] * corner[n] for n in range(3)]
            self.face(at, across, up, abs(across.dot(Vector(size))), abs(up.dot(Vector(size))), tile, cell, tint)

    def cylinder(self, axis, middle, radius, length, sides, tile, tint=1.0, ends=True, end_tint=None):
        """`axis` is F, L or Z. The ends are single faces."""
        first, second = {0: (L, Z), 1: (Z, F), 2: (F, L)}[[F, L, Z].index(axis)]
        middle = Vector(middle)
        ring = [(first * cos(2 * pi * n / sides) + second * sin(2 * pi * n / sides)) for n in range(sides)]
        low, high = middle - axis * length / 2, middle + axis * length / 2
        for n in range(sides):
            a, b = ring[n] * radius, ring[(n + 1) % sides] * radius
            self.polygon([low + a, low + b, high + b, high + a], tile, [(0.1, 0.1), (0.2, 0.1), (0.2, 0.4), (0.1, 0.4)], tint)
        if ends:
            round_place = [(0.5 + 0.4 * cos(2 * pi * n / sides), 0.5 + 0.4 * sin(2 * pi * n / sides)) for n in range(sides)]
            tint = tint if end_tint is None else end_tint
            self.polygon([high + r * radius for r in ring], tile, round_place, tint)
            self.polygon([low + r * radius for r in reversed(ring)], tile, list(reversed(round_place)), tint)

    def planks(self, f, l, z, tile, width, along_f=False, cell=0.6):
        """Boards side by side, seen from above only. Each gets another part of the tile and its own shade."""
        across, long = (l, f) if along_f else (f, l)
        count = max(1, round((across[1] - across[0]) / width))
        width = (across[1] - across[0]) / count
        length = long[1] - long[0]
        pieces = max(1, ceil(length / cell))
        for n in range(count):
            a0, a1 = across[0] + n * width + 0.006, across[0] + (n + 1) * width - 0.006
            u = self.random.uniform(0, 1 - width / TILE)
            share = min(1, length / TILE)
            v = self.random.uniform(0, 1 - share)
            shade = self.random.uniform(0.8, 1.1)
            for piece in range(pieces):
                b0, b1 = long[0] + length * piece / pieces, long[0] + length * (piece + 1) / pieces
                v0, v1 = v + share * piece / pieces, v + share * (piece + 1) / pieces
                if along_f:
                    corners = [(b0, a1, z), (b0, a0, z), (b1, a0, z), (b1, a1, z)]
                else:
                    corners = [(a0, b0, z), (a1, b0, z), (a1, b1, z), (a0, b1, z)]
                self.polygon(corners, tile, [(u, v0), (u + width / TILE, v0), (u + width / TILE, v1), (u, v1)], shade)

    def lamp(self, axis, middle, radius, sides, color):
        """A disc that glows, looking along `axis`."""
        first, second = {0: (L, Z), 1: (Z, F), 2: (F, L)}[[F, L, Z].index(axis if axis in (F, L, Z) else -axis)]
        ring = [Vector(middle) + (first * cos(2 * pi * n / sides) + second * sin(2 * pi * n / sides)) * radius for n in range(sides)]
        self.lamps.append(([tuple(p) for p in (ring if axis in (F, L, Z) else reversed(ring))], color))

    def shadows(self, ground):
        """How much of the light from around reaches each point: less in corners, below roofs and
        near the ground."""
        tree = BVHTree.FromPolygons([Vector(p) for p in self.points], self.faces)
        random = Random(3)
        rays = []
        for _ in range(28):
            turn, out = random.uniform(0, 2 * pi), random.uniform(0, 1) ** 0.5
            rays.append((out * cos(turn), out * sin(turn), (1 - out * out) ** 0.5))
        reach, light = 0.9, []
        for face in self.faces:
            corners = [Vector(self.points[n]) for n in face]
            normal = sum(((corners[n] - corners[0]).cross(corners[n + 1] - corners[0]) for n in range(1, len(corners) - 1)), Vector()).normalized()
            middle = sum(corners, Vector()) / len(corners)
            side = normal.orthogonal().normalized()
            other = normal.cross(side)
            for corner in corners:
                start = corner + normal * 0.02 + (middle - corner).normalized() * 0.02
                dark = 0
                for x, y, up in rays:
                    hit = tree.ray_cast(start, side * x + other * y + normal * up, reach)
                    if hit[0] is not None:
                        dark += 1 - hit[3] / reach
                share = max(0.22, 1 - 1.15 * dark / len(rays))
                if ground:
                    share *= 0.5 + 0.5 * min(1, max(0, corner.z / 0.45))
                light.append(share)
        return light

    def save(self, name, ground=True):
        light = self.shadows(ground)
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata([(l, -f, z) for f, l, z in self.points], [], self.faces)
        layer = mesh.uv_layers.new(name="UVMap").data
        for corner, place in zip(layer, self.places):
            corner.uv = place
        colors = mesh.color_attributes.new("Paint", "FLOAT_COLOR", "POINT")
        for color, tint, share in zip(colors.data, self.tints, light):
            color.color = (tint[0] * share, tint[1] * share, tint[2] * share, 1)
        mesh.materials.append(painted(self.picture))
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        for color in sorted({color for _, color in self.lamps}):
            points, faces = [], []
            for corners, _ in (lamp for lamp in self.lamps if lamp[1] == color):
                faces.append(tuple(range(len(points), len(points) + len(corners))))
                points += [(l, -f, z) for f, l, z in corners]
            glow = bpy.data.meshes.new(f"lamp-{color}")
            glow.from_pydata(points, [], faces)
            glow.materials.append(glowing(color))
            bpy.context.scene.collection.objects.link(bpy.data.objects.new(f"lamp-{color}", glow))
        bpy.context.preferences.filepaths.save_version = 0
        bpy.ops.wm.save_as_mainfile(filepath=str(models / f"{name}.blend"), compress=True)
        print(name, sum(len(face) - 2 for face in self.faces) + sum(len(c) - 2 for c, _ in self.lamps), "triangles")


def painted(picture):
    """The picture, multiplied with the colors of the points."""
    new = bpy.data.materials.new("paint")
    new.use_nodes = True
    tree = new.node_tree
    shader = tree.nodes["Principled BSDF"]
    image = tree.nodes.new("ShaderNodeTexImage")
    image.image = picture.image()
    color = tree.nodes.new("ShaderNodeVertexColor")
    color.layer_name = "Paint"
    mix = tree.nodes.new("ShaderNodeMix")
    mix.data_type, mix.blend_type = "RGBA", "MULTIPLY"
    mix.inputs["Factor"].default_value = 1
    tree.links.new(image.outputs["Color"], mix.inputs["A"])
    tree.links.new(color.outputs["Color"], mix.inputs["B"])
    tree.links.new(mix.outputs["Result"], shader.inputs["Base Color"])
    shader.inputs["Roughness"].default_value = 0.8
    return new


GLOW = {"warm": (1, 0.82, 0.5), "red": (1, 0.08, 0.04)}


def glowing(color):
    new = bpy.data.materials.new(f"lamp-{color}")
    new.use_nodes = True
    shader = new.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*GLOW[color], 1)
    shader.inputs["Emission Color"].default_value = (*GLOW[color], 1)
    shader.inputs["Emission Strength"].default_value = 1
    return new


# --- What all three vehicles share -------------------------------------------------------------

WIDE = 1.21     # Half the width: 1 cm more than the boxes of the map.
DECK = 0.81     # The top of the deck above the rails: also 1 cm more.
UNDER = 0.52    # The bottom of the frame: a light beam, so that wheels, springs and axle boxes show below it.
TANK = 0.3      # The top of what hangs between the wheels.
HOOD = 0.85     # Half the width of the engine's hood, which leaves a walkway on each side.


def underframe(model, half, axles, side, beam, top, lights=None):
    """The frame as a light beam all around, wheels, axle boxes with springs, buffers and hooks."""
    model.box((-half, half), (-WIDE, WIDE), (UNDER, DECK),
              {"left": side, "right": side, "front": beam, "back": beam, "top": top, "bottom": "steel"}, cell=0.4)
    # A lip below the upper edge, which throws a little shadow.
    for way in (-1, 1):
        model.box((-half, half), sorted((way * WIDE, way * (WIDE + 0.02))), (DECK - 0.07, DECK), "rust" if side != "frame" else "black", cell=1.5)
    for axle in axles:
        model.cylinder(L, (axle, 0, 0.4), 0.055, 1.5, 6, "steel", ends=False)
        for way in (-1, 1):
            model.cylinder(L, (axle, way * 0.75, 0.4), 0.4, 0.13, 16, "steel", tint=2.6, end_tint=1.0)
            model.cylinder(L, (axle, way * 0.70, 0.4), 0.44, 0.03, 16, "steel", tint=1.3)
            model.cylinder(L, (axle, way * 0.83, 0.4), 0.13, 0.05, 8, "rust")
            # The axle box outside of the wheel, its leaf spring above, the irons that hold the
            # spring to the beam, and the guides of the box.
            outer = sorted((way * 0.84, way * 0.99))
            model.box((axle - 0.14, axle + 0.14), outer, (0.27, 0.5), "steel", tint=1.7, cell=1)
            model.box((axle - 0.07, axle + 0.07), sorted((way * 0.99, way * 1.01)), (0.33, 0.45), "rust", cell=1)
            spring = sorted((way * 0.87, way * 0.97))
            model.box((axle - 0.5, axle + 0.5), spring, (0.5, 0.535), "steel", tint=1.4, cell=1)
            model.box((axle - 0.36, axle + 0.36), spring, (0.535, 0.565), "steel", tint=1.2, cell=1)
            for end in (-1, 1):
                model.box(sorted((axle + end * 0.47, axle + end * 0.53)), spring, (0.47, UNDER), "steel", tint=1.5, cell=1)
                model.box(sorted((axle + end * 0.15, axle + end * 0.2)), sorted((way * 0.82, way * 1.0)), (0.2, UNDER), "steel", tint=1.3, cell=1)
    for end in (-1, 1):
        for way in (-1, 1):
            model.cylinder(F, (end * (half + 0.08), way * 0.85, 0.55), 0.06, 0.16, 8, "steel", tint=1.6, ends=False)
            model.cylinder(F, (end * (half + 0.18), way * 0.85, 0.55), 0.17, 0.045, 12, "steel", tint=2.2)
            model.box(sorted((end * half, end * (half + 0.02))), sorted((way * 0.68, way * 1.02)), (0.38, 0.72), "steel", tint=1.5, cell=1)
        # The hook, its plate and the link that hangs from it.
        model.box(sorted((end * half, end * (half + 0.02))), (-0.16, 0.16), (0.42, 0.68), "steel", tint=1.5, cell=1)
        model.box(sorted((end * half, end * (half + 0.2))), (-0.035, 0.035), (0.5, 0.6), "steel", tint=1.8, cell=1)
        model.box(sorted((end * (half + 0.13), end * (half + 0.2))), (-0.035, 0.035), (0.6, 0.66), "steel", tint=1.8, cell=1)
        model.box(sorted((end * (half + 0.12), end * (half + 0.17))), (-0.07, 0.07), (0.33, 0.5), "rust", cell=1)
        # A brake hose beside it.
        model.cylinder(Z, (end * (half + 0.05), 0.4, 0.36), 0.025, 0.28, 6, "steel", tint=1.2)
        if lights and lights.get(end):
            for way in (-1, 1):
                model.cylinder(F, (end * (half + 0.025), way * 1.0, 0.62), 0.07, 0.05, 10, "steel", tint=1.5)
                model.lamp(F * end, (end * (half + 0.052), way * 1.0, 0.62), 0.05, 10, lights[end])


def steps(model, at, way):
    """A step below the frame, hanging on two straps."""
    low, high = sorted((way * 0.86, way * 1.2))
    model.box((at - 0.2, at + 0.2), (low, high), (0.03, 0.07), "tread", cell=1)
    for end in (-0.2, 0.17):
        model.box((at + end, at + end + 0.03), sorted((way * 1.17, way * 1.2)), (0.07, UNDER), "steel", tint=1.6, cell=1)


# --- The four models ---------------------------------------------------------------------------

def engine():
    """A small yard engine: a low hood in front, and a cab that is open to the left, where the
    platform is, and to the back, where the wagons are."""
    model = Model(vehicle_picture("engine", 1024, 11), 1)
    underframe(model, 3.01, (-1.75, 1.75), "frame", "hazard", "tread", {1: "warm", -1: "red"})
    for way in (-1, 1):
        steps(model, 2.75, way)
        steps(model, -2.75, way)
    # Fuel tank and air tank between the wheels.
    model.box((-0.75, 0.75), (-0.6, 0.6), (0.1, TANK + 0.1), "steel", tint=1.5)
    model.cylinder(F, (0, -1.02, 0.2), 0.09, 1.1, 8, "rust")

    # The hood.
    hood = 1.76
    model.box((0.39, 3.01), (-HOOD, HOOD), (DECK, hood), {"all": "orange", "top": "black", "back": "cream"}, skip="bottom", cell=0.35)
    model.box((0.39, 3.02), (-(HOOD + 0.015), (HOOD + 0.015)), (hood - 0.1, hood + 0.015), "black", skip="bottom back", cell=0.8)
    model.box((0.39, 3.02), (-(HOOD + 0.01), (HOOD + 0.01)), (DECK, DECK + 0.12), "black", skip="bottom back top", cell=0.8)
    for way in (-1, 1):
        side = sorted((way * HOOD, way * (HOOD + 0.015)))
        model.box((1.05, 2.55), side, (1.02, 1.56), {"left": "grille", "right": "grille", "all": "black"}, cell=0.8)
        # Doors to the motor, as thin plates with hinges, and a handrail on posts.
        model.box((0.5, 0.95), side, (0.98, 1.6), "orange", tint=0.9, cell=0.8)
        for hinge in (1.1, 1.48):
            model.box((0.5, 0.56), sorted((way * (HOOD + 0.015), way * (HOOD + 0.03))), (hinge, hinge + 0.05), "steel", tint=1.6, cell=1)
        rail = sorted((way * (HOOD + 0.04), way * (HOOD + 0.07)))
        model.box((0.46, 2.96), rail, (1.63, 1.66), "yellow", cell=0.7)
        for post in (0.5, 1.3, 2.1, 2.9):
            model.box((post, post + 0.03), sorted((way * HOOD, way * (HOOD + 0.07))), (1.63, 1.655), "yellow", cell=1)
    # The radiator in front, with the headlight in its middle.
    model.box((3.01, 3.03), (-0.68, 0.68), (0.95, 1.62), {"front": "grille", "all": "black"}, cell=0.8)
    model.cylinder(F, (3.08, 0, 1.35), 0.2, 0.14, 14, "black", tint=1.6)
    model.cylinder(F, (3.1, 0, 1.35), 0.215, 0.03, 14, "steel", tint=3.5)
    model.lamp(F, (3.152, 0, 1.35), 0.165, 14, "warm")
    model.box((3.01, 3.035), (-0.45, 0.45), (1.64, 1.72), "hazard", cell=1)
    # Grab rails at the corners of the nose, and hatches on top.
    for way in (-1, 1):
        model.cylinder(Z, (2.98, way * (HOOD + 0.055), 1.24), 0.018, 0.84, 6, "yellow")
        model.box((2.93, 3.0), sorted((way * 0.65, way * 0.75)), (hood + 0.015, hood + 0.05), "steel", tint=1.6, cell=1)
    for at in (0.6, 1.45):
        model.box((at, at + 0.7), (-0.7, 0.1), (hood + 0.015, hood + 0.035), "black", skip="bottom", tint=1.5, cell=1)
        model.box((at + 0.3, at + 0.4), (-0.02, 0.04), (hood + 0.035, hood + 0.06), "steel", tint=2.5, skip="bottom", cell=1)
    # Exhaust, a filler cap and a sand box on top.
    model.cylinder(Z, (2.25, 0.35, hood + 0.25), 0.075, 0.5, 10, "steel", tint=1.4)
    model.cylinder(Z, (2.25, 0.35, hood + 0.5), 0.095, 0.05, 10, "rust")
    model.cylinder(Z, (1.2, -0.4, hood + 0.03), 0.11, 0.06, 10, "yellow")
    model.box((2.5, 2.85), (-0.6, -0.1), (hood, hood + 0.09), "black", skip="bottom", tint=1.5, cell=1)
    # A pipe along the right side, above the deck.
    model.cylinder(F, (1.7, -(HOOD + 0.05), 0.93), 0.03, 2.4, 6, "rust")

    # The cab: a low wall on the right, four posts and a roof.
    roof = 2.79
    model.box((-3.01, 0.41), (-WIDE, -1.09), (DECK, 1.71), {"all": "orange", "left": "cream", "top": "black"}, skip="bottom", cell=0.35)
    model.box((-3.02, 0.42), (-WIDE - 0.012, -WIDE), (DECK, DECK + 0.14), "black", cell=0.8)
    model.box((-3.02, 0.42), (-WIDE - 0.012, -1.08), (1.69, 1.73), "black", cell=0.8)
    model.box((-2.2, -0.5), (-WIDE - 0.012, -WIDE), (1.1, 1.45), "hazard", cell=1)
    for way in (-1, 1):
        side = sorted((way * 1.04, way * WIDE))
        model.box((-3.01, -2.84), side, (DECK, roof), "orange", skip="bottom top", cell=0.35)
        model.box((0.24, 0.41), side, (hood if way > 0 else 1.71, roof), "orange", skip="top", cell=0.35)
        # Beams below the roof.
        model.box((-2.84, 0.24), sorted((way * 1.1, way * WIDE)), (roof - 0.14, roof), "orange", skip="top", cell=0.5)
        # A grab rail at each post of the open side and at the back.
        model.cylinder(Z, (-2.925, way * 1.0, 1.45), 0.02, 0.9, 6, "yellow")
    # The closed side has a window frame above its wall: a post, and a rail to lean on.
    model.box((-1.34, -1.26), (-WIDE, -1.1), (1.73, roof - 0.14), "orange", skip="top bottom", cell=0.6)
    model.box((-2.84, 0.24), (-1.1, -1.03), (1.7, 1.735), "bench", cell=0.8)
    # In front, one wide window without a bar, so that the driver sees the track, and a wiper
    # that stopped halfway. Beside the hood, the front of the cab is closed up to the window.
    for way in (-1, 1):
        model.box((0.33, 0.41), sorted((way * HOOD, way * 1.09)), (DECK, hood), {"all": "orange", "back": "cream", "top": "black"}, skip="bottom", cell=0.35)
    model.box((0.405, 0.42), (-0.62, -0.6), (hood + 0.05, hood + 0.5), "steel", tint=2, cell=1)
    model.box((-3.01, -2.84), (-1.04, 1.04), (roof - 0.14, roof), "orange", skip="top", cell=0.5)
    model.box((0.24, 0.41), (-1.04, 1.04), (roof - 0.2, roof), "orange", skip="top", cell=0.5)
    # Below the front post on the open side, the hood ends: a short piece closes the corner.
    model.box((0.24, 0.41), (1.04, WIDE), (DECK, hood), {"all": "orange", "right": "cream"}, skip="bottom top", cell=0.35)
    model.box((-3.12, 0.62), (-1.27, 1.27), (roof, roof + 0.07), {"all": "black", "bottom": "cream"}, cell=0.45)
    model.box((-3.0, 0.5), (-1.05, 1.05), (roof + 0.07, roof + 0.12), "black", skip="bottom", cell=0.9, tint=1.3)
    # Horns and a lamp on the roof, a lamp below it.
    for way, long in ((0.4, 0.42), (0.55, 0.32)):
        model.cylinder(F, (0.3 + long / 2, way, roof + 0.19), 0.035, long, 8, "yellow", ends=False)
        model.cylinder(F, (0.3 + long + 0.02, way, roof + 0.19), 0.06, 0.05, 8, "yellow")
        model.box((0.32, 0.36), (way - 0.02, way + 0.02), (roof + 0.12, roof + 0.17), "steel", cell=1)
    model.box((-1.45, -1.15), (-0.12, 0.12), (roof - 0.05, roof), "steel", tint=2, cell=1)
    model.lamps.append(([(-1.43, 0.1, roof - 0.051), (-1.17, 0.1, roof - 0.051), (-1.17, -0.1, roof - 0.051), (-1.43, -0.1, roof - 0.051)], "warm"))
    # The driver's panel on the back of the hood, with a brake wheel and a lever.
    model.box((0.31, 0.39), (-0.75, 0.25), (1.28, 1.74), {"back": "gauges", "all": "black"}, cell=1, tint=1.4)
    model.cylinder(F, (0.3, 0.6, 1.4), 0.16, 0.03, 12, "steel", tint=2.2)
    model.cylinder(F, (0.34, 0.6, 1.4), 0.025, 0.1, 6, "steel", tint=2.2)
    model.box((0.2, 0.39), (-0.93, -0.88), (1.15, 1.2), "steel", tint=2.2, cell=1)
    model.box((0.18, 0.23), (-0.935, -0.875), (1.15, 1.32), "hazard", cell=1)
    # A number plate on the closed side.
    model.box((-2.75, -2.35), (-WIDE - 0.015, -WIDE), (1.2, 1.42), "black", cell=1, tint=0.6)
    model.save("engine")


def wagon_flat():
    """A flat wagon with a deck of boards, and four pins that hold a container."""
    model = Model(vehicle_picture("wagon-flat", 1024, 23), 2)
    half = 3.51
    underframe(model, half, (-2.25, 2.25), "sill", "green", "rust")
    model.planks((-half + 0.1, half - 0.1), (-1.1, 1.1), DECK + 0.006, "deck", 0.22)
    for end in (-1, 1):
        for way in (-1, 1):
            model.box(sorted((end * 2.84, end * 2.96)), sorted((way * 1.04, way * 1.16)), (DECK, DECK + 0.05), "yellow", skip="bottom", cell=1)
            model.box(sorted((end * 2.87, end * 2.93)), sorted((way * 1.07, way * 1.13)), (DECK + 0.05, DECK + 0.1), "steel", tint=2.5, skip="bottom", cell=1)
        steps(model, end * 3.2, 1)
        steps(model, end * 3.2, -1)
    for way in (-1, 1):
        # Pockets for stakes, and rings to tie loads down.
        for n in range(8):
            at = -3.15 + n * 0.9
            if abs(abs(at) - 2.25) > 0.7:
                model.box((at - 0.06, at + 0.06), sorted((way * WIDE, way * (WIDE + 0.04))), (0.52, DECK - 0.07), "dark-green", cell=1)
        # A rod below that keeps the frame straight.
        model.box((-1.3, 1.3), sorted((way * 0.55, way * 0.6)), (0.12, 0.16), "steel", tint=1.5, cell=1.5)
        for end in (-1, 1):
            model.box(sorted((end * 1.3, end * 1.35)), sorted((way * 0.55, way * 0.6)), (0.12, UNDER), "steel", tint=1.5, cell=1)
    model.box((-0.5, 0.5), (-0.4, 0.4), (0.13, TANK), "steel", tint=1.4)
    # The wheel of the hand brake, on one end.
    model.cylinder(F, (-half - 0.07, -0.55, 0.62), 0.14, 0.025, 10, "rust")
    model.cylinder(F, (-half - 0.03, -0.55, 0.62), 0.02, 0.06, 6, "steel", tint=2)
    model.save("wagon-flat")


def wagon_open():
    """A wagon with low sides, two benches, a way in from the left and one in front."""
    model = Model(vehicle_picture("wagon-open", 1024, 37), 3)
    half, top, thick = 3.01, 1.71, 1.09
    underframe(model, half, (-1.75, 1.75), "sill", "green", "rust")
    model.planks((-2.9, 2.9), (-thick, thick), DECK + 0.006, "deck", 0.2, along_f=True, cell=0.5)
    sides = {"all": "green", "top": "rust"}
    walls = [
        ((-half, half), (-WIDE, -thick)),                       # right
        ((-half, -2.89), (-thick, WIDE)),                       # back
        ((-2.89, -0.8), (thick, WIDE)), ((0.8, half), (thick, WIDE)),   # left, with the way in
        ((2.89, half), (-thick, -0.7)), ((2.89, half), (0.7, thick)),   # front, with the way to the flat wagon
    ]
    for f, l in walls:
        model.box(f, l, (DECK, top), sides, skip="bottom", cell=0.45)
        # A rim on top, a little wider than the wall.
        model.box((f[0] - 0.012, f[1] + 0.012), (l[0] - 0.012, l[1] + 0.012), (top - 0.04, top + 0.012), "rust", cell=0.8)
    # Ribs outside.
    for way in (-1, 1):
        for n in range(9):
            at = -2.9 + n * 0.725
            if way < 0 or abs(at) > 0.85:
                model.box((at - 0.04, at + 0.04), sorted((way * WIDE, way * (WIDE + 0.035))), (DECK - 0.07, top - 0.04), "dark-green", tint=1.3, cell=1)
    for at in (-0.8, 0, 0.8):
        model.box((-half - 0.035, -half), (at - 0.04, at + 0.04), (DECK - 0.07, top - 0.04), "dark-green", tint=1.3, cell=1)
    # Posts and grab rails beside the two ways in.
    for at in (-0.8, 0.8):
        model.box(sorted((at, at + (0.06 if at > 0 else -0.06))), (thick - 0.01, WIDE + 0.01), (DECK, top + 0.25), "yellow", skip="bottom", cell=0.5)
    for at in (-0.7, 0.7):
        model.box((2.88, half + 0.01), sorted((at, at + (0.06 if at > 0 else -0.06))), (DECK, top + 0.25), "yellow", skip="bottom", cell=0.5)
    # Two benches: boxes of steel with boards on top.
    seat = 1.26
    model.box((-2.89, -2.44), (-thick, thick), (DECK, seat - 0.03), "dark-green", skip="bottom back", cell=0.45)
    model.planks((-2.9, -2.42), (-thick, thick), seat, "bench", 0.16, cell=0.45)
    model.box((-2.44, -2.42), (-thick, thick), (seat - 0.05, seat), "bench", tint=0.8, cell=0.8)
    model.box((-2.44, 2.41), (-thick, -0.64), (DECK, seat - 0.03), "dark-green", skip="bottom right back", cell=0.45)
    model.planks((-2.44, 2.43), (-thick, -0.62), seat, "bench", 0.155, along_f=True, cell=0.45)
    model.box((-2.42, 2.43), (-0.64, -0.62), (seat - 0.05, seat), "bench", tint=0.8, cell=0.8)
    model.box((2.41, 2.43), (-thick, -0.62), (seat - 0.05, seat), "bench", tint=0.8, cell=0.8)
    # Backs for the benches, as two boards on the walls.
    for low in (1.36, 1.52):
        model.box((-2.44, 2.41), (-thick, -thick + 0.025), (low, low + 0.13), "bench", cell=0.6)
        model.box((-2.89, -2.865), (-thick + 0.03, thick), (low, low + 0.13), "bench", cell=0.6)
    model.box((-0.5, 0.5), (-0.4, 0.4), (0.13, TANK), "steel", tint=1.4)
    model.save("wagon-open")


def container(name, paint, chipped, seed):
    """6 m long and 2.4 m wide and high, with doors at its back. It stands on its origin."""
    model = Model(container_picture(name, paint, chipped, seed), seed)
    long, wide, high = 3.01, 1.21, 2.41
    model.box((-long, long), (-wide, wide), (0, high), {"all": "ribs", "back": "paint", "bottom": "steel"}, cell=0.75)
    edge = 0.018
    for end in (-1, 1):
        for way in (-1, 1):
            f, l = sorted((end * (long - 0.1), end * (long + edge))), sorted((way * (wide - 0.1), way * (wide + edge)))
            model.box(f, l, (0, high + edge), "paint", tint=0.85, cell=1.3)
            for low in (-0.004, high - 0.1):
                model.box(sorted((end * (long - 0.17), end * (long + edge + 0.008))), sorted((way * (wide - 0.15), way * (wide + edge + 0.008))),
                          (low, low + 0.125), "steel", tint=2.2, cell=1)
        # Rails along the ends, below and on top.
        for low, tall in ((0, 0.13), (high - 0.11, 0.11 + edge)):
            model.box(sorted((end * (long - 0.05), end * (long + edge))), (-wide + 0.1, wide - 0.1), (low, low + tall), "paint", tint=0.85, cell=1.5)
    for way in (-1, 1):
        for low, tall in ((0, 0.13), (high - 0.11, 0.11 + edge)):
            model.box((-long + 0.1, long - 0.1), sorted((way * (wide - 0.05), way * (wide + edge))), (low, low + tall), "paint", tint=0.85, cell=1.5)
        # Pockets for a forklift.
        for at in (-1.0, 1.0):
            model.box((at - 0.18, at + 0.18), sorted((way * (wide + edge), way * (wide + edge + 0.004))), (0.015, 0.11), "steel", tint=0.5, cell=1)
    # Two doors with bars, handles and hinges.
    back = -long
    for way in (-1, 1):
        model.box((back - 0.012, back), sorted((way * 0.01, way * (wide - 0.11))), (0.14, high - 0.12), "paint", tint=1.08, skip="front", cell=0.8)
        for bar in (0.3, 0.78):
            model.cylinder(Z, (back - 0.035, way * bar, high / 2), 0.018, high - 0.2, 6, "steel", tint=3)
            model.box((back - 0.05, back - 0.012), (way * bar - 0.05, way * bar + 0.05), (1.0, 1.04), "steel", tint=3, cell=1)
            model.box((back - 0.06, back - 0.045), sorted((way * bar, way * (bar - 0.3))), (1.05, 1.08), "steel", tint=3, cell=1)
        for hinge in (0.35, 0.95, 1.55, 2.1):
            model.box((back - 0.025, back - 0.012), sorted((way * (wide - 0.24), way * (wide - 0.1))), (hinge, hinge + 0.05), "steel", tint=2.2, cell=1)
    # A plate with the number, on the front and on each side.
    model.box((long, long + 0.006), (0.3, 0.95), (1.75, 2.1), "rust", tint=0.5, cell=1)
    model.save(name, ground=False)


def start():
    bpy.ops.wm.read_factory_settings(use_empty=True)


for make in (engine, wagon_flat, wagon_open,
             lambda: container("container-blue", (0.13, 0.27, 0.43), 0.6, 5),
             lambda: container("container-rust", (0.42, 0.19, 0.10), 0.5, 6)):
    start()
    make()
