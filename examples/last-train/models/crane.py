# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes the crane of the crane yard as four models, because the game moves three of them:
crane-bridge.blend, crane-trolley.blend, crane-hook.blend and crane-cabin.blend.
Afterwards, import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/crane.py

They fit the shapes of the entities `crane-bridge`, `crane-trolley` and `crane-hook` of the map:
The shapes that the map gives each entity are `unseen` and only stop players.
- The bridge spans 22.6 m along X, as two girders with a gap of 0.3 m for the cable. Its origin is in its middle, at the height of the top of
  the rails, which its wheels touch 11 m to each side. The top of its girders is 1 m higher.
- The trolley stands on the girders. Its origin is in its middle, at the top of the girders.
- The hook has its origin in the middle of the bottom of its block, which sits on the load.
  Its cable is 6.8 m long, because the map draws the hook at its highest place.
- The cabin has its origin in the middle of its floor. Its front, with the controls, is -Y,
  and its door is at -X.
What moves has orange and black stripes.
"""

import sys

sys.dont_write_bytecode = True
from math import cos, pi, sin
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parts import BLACK, DARK, ORANGE, PAINT, RUBBER, STEEL, WARM, Model  # noqa: E402

RAIL_PAINT = (196, 158, 64)
CABIN = (112, 124, 118)


def bridge():
    new = Model("crane-bridge")
    half = 11.32
    # Two box girders with a gap between them, where the cable of the hook hangs. The shape of
    # the map is `unseen` and only stops players, so nothing of it shows in the gap.
    for side in (-1, 1):
        low, high = sorted((side * 0.16, side * 0.51))
        new.box((-half, low, 0.3), (half, high, 1.01), PAINT, cut=(18, 1, 2))
        low, high = sorted((side * 0.13, side * 0.55))
        new.box((-half, low, 0.96), (half, high, 1.02), STEEL, cut=(18, 1, 1))
        new.box((-half, low, 0.26), (half, high, 0.31), STEEL, cut=(18, 1, 1))
    # Plates tie the girders together at the ends, beyond where the trolley goes.
    for x in (-10.4, -8.2, -6.0, 6.0, 8.2, 10.4):
        new.box((x - 0.15, -0.16, 0.4), (x + 0.15, 0.16, 0.9), STEEL)
    for end in (-1, 1):
        near, far = sorted((end * 5.3, end * 11.3))
        for side in (-1, 1):
            # Ribs on the sides, and a rail to hold on to, where the trolley never comes.
            for rib in range(5):
                at = near + 0.5 + rib * 1.25
                low, high = sorted((side * 0.51, side * 0.545))
                new.box((at - 0.02, low, 0.31), (at + 0.02, high, 0.96), STEEL, skip="zZ" + ("y" if side > 0 else "Y"))
            y = side * 0.5
            for post in range(6):
                x = near + 0.06 + post * (far - near - 0.12) / 5
                new.box((x - 0.025, y - 0.025, 1.02), (x + 0.025, y + 0.025, 2.0), RAIL_PAINT, skip="z")
            for height in (1.5, 2.0):
                new.box((near, y - 0.025, height - 0.025), (far, y + 0.025, height + 0.025), RAIL_PAINT, cut=(5, 1, 1))
        # The end carriage rides on the rail, with two wheels and a motor.
        x = end * 11
        new.box((x - 0.34, -1.5, 0.32), (x + 0.34, 1.5, 0.7), ORANGE, cut=(1, 6, 1))
        outer = x + end * 0.346
        new.stripes((outer, -end * 1.5, 0.32), (0, end * 3.0, 0), (0, 0, 0.38), 0.19)
        for y in (-1.1, 1.1):
            new.tube((x - 0.14, y, 0.26), (x + 0.14, y, 0.26), 0.26, DARK, sides=14)
            new.tube((x - 0.36, y, 0.26), (x + 0.36, y, 0.26), 0.07, STEEL, sides=8)
            # Rubber buffers at both ends.
            new.tube((x, y * 1.36, 0.5), (x, y * 1.46, 0.5), 0.1, RUBBER, sides=10)
        new.box((x - 0.25, 0.62, 0.7), (x + 0.25, 1.25, 1.0), DARK)
        new.tube((x - end * 0.18, 0.93, 0.85), (x - end * 0.55, 0.93, 0.85), 0.13, STEEL, sides=10)
    new.save(reach=0.6, floor=None, wear=1.0, grain=0.9)


def trolley():
    new = Model("crane-trolley")
    # The deck and the two skirts beside the girder are a little larger than the shapes of the
    # map, which are inside of them.
    new.box((-1.01, -0.81, -0.01), (1.01, 0.81, 0.41), ORANGE, cut=(4, 4, 1))
    for side in (-1, 1):
        low, high = sorted((side * 0.81, side * 0.49))
        new.box((-1.01, low, -0.71), (1.01, high, -0.01), ORANGE, cut=(4, 1, 2), skip="Z")
        new.stripes((side * 1.01, side * 0.814, -0.71), (-side * 2.02, 0, 0), (0, 0, 0.6), 0.2)
    for end in (-1, 1):
        new.stripes((end * 1.014, -end * 0.81, -0.01), (0, end * 1.62, 0), (0, 0, 0.42), 0.14)
        # A rail to hold on to at each end.
        for y in (-0.76, 0.76):
            new.box((end * 0.96 - 0.02, y - 0.02, 0.41), (end * 0.96 + 0.02, y + 0.02, 1.3), RAIL_PAINT, skip="z")
        new.box((end * 0.96 - 0.02, -0.76, 1.26), (end * 0.96 + 0.02, 0.76, 1.3), RAIL_PAINT)
    # A dark plate with a hole, where the cables go down.
    new.box((-0.3, -0.3, 0.41), (0.3, 0.3, 0.43), BLACK, skip="z", wear=0)
    # The drum of the hoist stands above it, with its bearings, its gears and its motor.
    new.tube((-0.42, 0, 0.75), (0.42, 0, 0.75), 0.2, STEEL, sides=14)
    for ring in range(-3, 4):
        new.tube((ring * 0.1 - 0.02, 0, 0.75), (ring * 0.1 + 0.02, 0, 0.75), 0.215, DARK, sides=14, ends=False)
    for x in (-0.45, 0.45):
        new.tube((x - 0.03, 0, 0.75), (x + 0.03, 0, 0.75), 0.28, DARK, sides=14)
        new.box((x - 0.06, -0.16, 0.41), (x + 0.06, 0.16, 0.75), DARK, skip="zZ")
    new.box((0.5, -0.32, 0.41), (0.9, 0.32, 0.95), PAINT, skip="z")
    new.tube((-0.9, 0, 0.75), (-0.48, 0, 0.75), 0.18, PAINT, sides=12)
    new.box((-0.86, -0.22, 0.41), (-0.54, 0.22, 0.6), DARK, skip="zZ")
    new.save(reach=0.35, floor=None, wear=0.8, grain=1.6)


def hook():
    new = Model("crane-hook")
    # The block is a little larger than its shape in the map, which is inside of it.
    new.box((-0.41, -0.41, -0.01), (0.41, 0.41, 0.41), ORANGE, cut=(2, 2, 1))
    for turn in range(4):
        new.push(turn=turn * 90)
        new.stripes((-0.41, -0.414, -0.01), (0.82, 0, 0), (0, 0, 0.42), 0.14)
        new.pop()
    # Two sheaves look out of its top, and the cable goes up from between them to the trolley.
    for y in (-0.16, 0.16):
        new.tube((-0.06, y, 0.41), (0.06, y, 0.41), 0.15, STEEL, sides=14)
        new.tube((-0.1, y, 0.41), (0.1, y, 0.41), 0.04, DARK, sides=8)
    new.box((-0.12, -0.34, 0.41), (-0.08, 0.34, 0.5), DARK, skip="z")
    new.box((0.08, -0.34, 0.41), (0.12, 0.34, 0.5), DARK, skip="z")
    new.tube((0, 0, 0.41), (0, 0, 7.2), 0.034, BLACK, sides=8, wear=0)
    # The hook hangs below, and is inside of the load while it carries one.
    new.tube((0, 0, -0.16), (0, 0, 0.0), 0.055, STEEL, sides=10)
    path, thick = [(0, 0, -0.14)], [0.05]
    for step in range(11):
        angle = -step * 1.3 * pi / 10
        path.append((0, -0.13 + 0.13 * cos(angle), -0.3 + 0.13 * sin(angle)))
        thick.append(0.055 if step < 8 else 0.055 - (step - 7) * 0.014)
    new.pipe(path, thick, STEEL, sides=8)
    new.save(reach=0.3, floor=None, wear=0.8, grain=3.0)


def cabin():
    new = Model("crane-cabin")
    out, top = 1.04, 2.3
    # A frame around the floor, and a post at each corner.
    for low, high in (((-out, -out, -0.24), (out, -1.0, 0.03)), ((-out, 1.0, -0.24), (out, out, 0.03)),
                      ((-out, -1.0, -0.24), (-1.0, 1.0, 0.03)), ((1.0, -1.0, -0.24), (out, 1.0, 0.03))):
        new.box(low, high, DARK)
    for x in (-1, 1):
        for y in (-1, 1):
            low = (min(x * out, x * 0.96), min(y * out, y * 0.96), 0.03)
            high = (max(x * out, x * 0.96), max(y * out, y * 0.96), top)
            new.box(low, high, CABIN, cut=(1, 1, 3), skip="zZ")
    glass = new.glass("glass", (150, 190, 200), 0.3)
    # The front, the back and the side at +X: a panel below, and a window above it.
    walls = [((-0.96, -out), (0.96, -1.0), "x"), ((-0.96, 1.0), (0.96, out), "x"), ((1.0, -0.96), (out, 0.96), "y")]
    for (x1, y1), (x2, y2), across in walls:
        new.box((x1, y1, 0.03), (x2, y2, 1.0), CABIN, cut=(2, 2, 1) if across == "x" else (1, 2, 1))
        if across == "x":
            new.box((x1, min(y1, y2 * 0.85), 1.0), (x2, max(y2, y1 * 0.85), 1.06), DARK)
        else:
            new.box((0.88, y1, 1.0), (x2, y2, 1.06), DARK)
        new.box((x1, y1, top - 0.1), (x2, y2, top), CABIN)
        if across == "x":
            y = (y1 + y2) / 2
            new.box((-0.02, y1, 1.06), (0.02, y2, top - 0.1), DARK, skip="zZ")
            new.face([(x1, y, 1.06), (x2, y, 1.06), (x2, y, top - 0.1), (x1, y, top - 0.1)], (150, 190, 200), glass)
            new.face([(x2, y, 1.06), (x1, y, 1.06), (x1, y, top - 0.1), (x2, y, top - 0.1)], (150, 190, 200), glass)
        else:
            x = (x1 + x2) / 2
            new.face([(x, y1, 1.06), (x, y2, 1.06), (x, y2, top - 0.1), (x, y1, top - 0.1)], (150, 190, 200), glass)
            new.face([(x, y2, 1.06), (x, y1, 1.06), (x, y1, top - 0.1), (x, y2, top - 0.1)], (150, 190, 200), glass)
    # The door at -X is only a frame, because the ladder ends there.
    new.box((-out, -0.96, top - 0.1), (-1.0, 0.96, top), CABIN)
    # The roof, with a warm lamp above the door that shows the way up.
    new.box((-1.14, -1.2, top), (1.14, 1.14, top + 0.08), DARK, cut=(2, 2, 1))
    new.box((-0.9, -0.9, top + 0.08), (0.9, 0.9, top + 0.14), DARK, skip="z")
    warm = new.glow("lamp", WARM, 1.0)
    new.box((-1.12, -0.16, top - 0.22), (-1.05, 0.16, top - 0.1), DARK, skip="Z")
    new.box((-1.16, -0.13, top - 0.2), (-1.12, 0.13, top - 0.12), WARM, warm, wear=0)
    # A desk below the front window, around the box of the controls.
    new.box((-0.7, -0.96, 0.78), (0.7, -0.56, 0.84), DARK)
    new.box((-0.7, -0.96, 0.84), (-0.3, -0.7, 0.92), STEEL)
    new.box((0.3, -0.96, 0.84), (0.7, -0.7, 0.92), STEEL)
    new.save(reach=0.5, floor=None, wear=0.7, grain=1.8)


bridge()
trolley()
hook()
cabin()
