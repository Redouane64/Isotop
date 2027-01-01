# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes terminal.blend, which shows colors of points, a glow that comes from a picture, and
a cloth with a single layer of triangles. Afterwards, import-models turns it into a .glb file.

    blender --background --factory-startup --python-exit-code 1 --python examples/test-level/models/terminal.py
"""

from math import cos, pi, sin
from pathlib import Path
from random import Random

import bpy

models = Path(__file__).resolve().parent


def material(name):
    new = bpy.data.materials.new(name)
    new.use_nodes = True
    return new, new.node_tree.nodes["Principled BSDF"], new.node_tree


def add(name, points, faces, look):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(points, [], faces)
    mesh.materials.append(look)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def painted(name):
    """A material that shows the colors of the points, without any picture."""
    new, shader, tree = material(name)
    color = tree.nodes.new("ShaderNodeVertexColor")
    color.layer_name = "Paint"
    tree.links.new(color.outputs["Color"], shader.inputs["Base Color"])
    return new


def paint(obj, color_at):
    colors = obj.data.color_attributes.new("Paint", "FLOAT_COLOR", "POINT")
    for point, color in zip(obj.data.vertices, colors.data):
        color.color = (*color_at(point.co), 1)


def mix(a, b, share):
    share = max(0, min(1, share))
    return tuple(x + (y - x) * share for x, y in zip(a, b))


def cabinet():
    """Rings of eight points, from the floor up. The screen leans back on top."""
    rings = [(0, 0), (0.05, 0), (0.3, 0), (0.6, 0), (0.95, 0), (1.45, 0.16), (1.5, 0.2)]
    half, depth, cut = 0.45, 0.28, 0.05
    points = []
    for height, back in rings:
        front = -depth + back
        points += [(x, y, height) for x, y in (
            (-half + cut, front), (half - cut, front), (half, front + cut), (half, depth - cut),
            (half - cut, depth), (-half + cut, depth), (-half, depth - cut), (-half, front + cut))]
    faces = [(ring * 8 + i, ring * 8 + (i + 1) % 8, ring * 8 + 8 + (i + 1) % 8, ring * 8 + 8 + i)
             for ring in range(len(rings) - 1) for i in range(8)]
    last = len(points) - 8
    faces += [tuple(range(last, last + 8)), tuple(reversed(range(8)))]
    body = add("cabinet", points, faces, painted("paint"))

    def color(place):
        # Rust creeps up from the floor, and the edges are worn.
        rust, blue, light = (0.16, 0.05, 0.015), (0.05, 0.16, 0.2), (0.16, 0.34, 0.38)
        return mix(mix(rust, blue, place.z / 0.55), light, (place.z - 0.6) / 0.9)
    paint(body, color)


def screen():
    width, height = 128, 64
    pixels = [(0.006, 0.02, 0.016)] * (width * height)
    random = Random(7)

    def fill(left, low, right, high, color):
        for y in range(low, high):
            pixels[y * width + left:y * width + right] = [color] * (right - left)
    green, amber = (0.1, 0.95, 0.5), (1, 0.55, 0.08)
    # Lines of text, and bars beside them.
    for line in range(7):
        at = 8
        while at < 64:
            word = random.randint(3, 12)
            fill(at, 52 - line * 7, min(at + word, 70), 55 - line * 7, green)
            at += word + 3
    for bar in range(5):
        fill(80 + bar * 8, 10, 85 + bar * 8, 16 + random.randint(4, 38), amber if bar == 3 else green)
    picture = bpy.data.images.new("screen", width, height)
    picture.pixels = [n for pixel in pixels for n in (*pixel, 1)]
    picture.pack()
    look, shader, tree = material("screen")
    node = tree.nodes.new("ShaderNodeTexImage")
    node.image = picture
    shader.inputs["Base Color"].default_value = (0.01, 0.015, 0.015, 1)
    tree.links.new(node.outputs["Color"], shader.inputs["Emission Color"])
    shader.inputs["Emission Strength"].default_value = 1
    # In front of the part that leans back.
    low, high = (-0.285 + 0.016, 1.0), (-0.285 + 0.128, 1.35)
    points = [(x, y, z) for y, z in (low, high) for x in (-0.35, 0.35)]
    obj = add("screen", points, [(0, 1, 3, 2)], look)
    place = obj.data.uv_layers.new(name="UVMap").data
    for corner, uv in zip(place, ((0, 0), (1, 0), (1, 1), (0, 1))):
        corner.uv = uv


def cloth():
    """It hangs over one side, and its lower end bends up, so that its back shows."""
    columns, rows = 8, 10
    points = []
    for row in range(rows + 1):
        down = row / rows
        for column in range(columns + 1):
            along = column / columns
            wave = 0.02 * sin(along * 5 * pi) * down
            # On top first, and then down the side and outwards.
            x = 0.2 + down * 1.3 if row < 3 else 0.47 + wave + 0.3 * (1 - cos((down - 0.2) * 1.8))
            z = 1.515 if row < 3 else 1.515 - (down - 0.2)
            points.append((x, -0.1 + along * 0.36, z))
    faces = [(r * (columns + 1) + c, (r + 1) * (columns + 1) + c, (r + 1) * (columns + 1) + c + 1,
              r * (columns + 1) + c + 1) for r in range(rows) for c in range(columns)]
    obj = add("cloth", points, faces, painted("cloth"))
    for face in obj.data.polygons:
        face.use_smooth = True
    paint(obj, lambda place: mix((0.55, 0.06, 0.02), (0.75, 0.4, 0.05), (1.3 - place.z) / 0.5))


bpy.ops.wm.read_factory_settings(use_empty=True)
cabinet()
screen()
cloth()
bpy.context.preferences.filepaths.save_version = 0
bpy.ops.wm.save_as_mainfile(filepath=str(models / "terminal.blend"), compress=True)
