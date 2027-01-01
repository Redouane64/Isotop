# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes barrier.blend, the barrier of timbers across the tunnel of the way out, and radio.blend for
the secret room.
Afterwards, import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/scenery.py

- The barrier is 5.6 m wide and 4 m high, as the map draws it. Its origin is on the floor in its
  middle, and its front, which the train hits, is -Y. Each timber is a little larger than a shape
  of the entity `barrier`, which is inside of it: four rows of boards, two posts in front of
  them and a beam on top.
- The radio is 0.4 m wide, with its origin in the middle of its bottom and its dial at -Y.
"""

import sys

sys.dont_write_bytecode = True
from math import cos, pi, sin
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parts import *  # noqa: E402, F403


def barrier():
    new = Model("barrier")
    woods = [(122, 88, 56), (108, 80, 54), (134, 98, 62), (98, 72, 48)]
    rows = [(0.24, 0.91), (1.19, 1.81), (2.09, 2.71), (2.99, 3.56)]
    for row, (low, high) in enumerate(rows):
        # Each row is two timbers that don't end at the same place.
        middle = (low + high) / 2 + (0.03 if row % 2 else -0.03)
        ends = [(-2.81 - 0.05 * ((row * 3) % 4), 2.81 + 0.04 * (row % 3)), (-2.81 - 0.03 * (row % 2), 2.81 + 0.05 * ((row + 2) % 3))]
        new.box((ends[0][0], -0.16, low), (ends[0][1], 0.16, middle - 0.008), woods[row], cut=(7, 1, 1))
        new.box((ends[1][0], -0.155, middle + 0.008), (ends[1][1], 0.165, high), woods[(row + 2) % 4], cut=(7, 1, 1))
    # Two posts in front, and the beam on top.
    new.box((0.94, -0.26, 0), (1.26, -0.14, 4.01), woods[3], cut=(1, 1, 5))
    new.box((-2.26, -0.26, 0), (-1.94, -0.14, 4.01), woods[3], cut=(1, 1, 5))
    new.box((-2.86, -0.21, 3.69), (2.86, 0.21, 4.02), woods[1], cut=(7, 1, 1))
    # A striped board says that this is where the track ends.
    new.box((-1.5, -0.185, 1.3), (0.6, -0.16, 1.7), ORANGE, skip="Y")
    new.stripes((-1.5, -0.188, 1.3), (2.1, 0, 0), (0, 0, 0.4), 0.2)
    # Heads of bolts where the boards are on the posts.
    for x in (1.1, -2.1):
        for low, high in rows:
            new.tube((x, -0.26, (low + high) / 2), (x, -0.275, (low + high) / 2), 0.035, DARK, sides=6)
    new.save(reach=0.5, strength=0.8, wear=0.8, rust=(58, 44, 34), grain=1.6)


def radio():
    new = Model("radio")
    new.box((-0.2, -0.08, 0.01), (0.2, 0.08, 0.26), GREEN_PAINT, cut=(2, 1, 1))
    for x in (-0.16, 0.16):
        new.box((x - 0.025, -0.06, 0), (x + 0.025, 0.06, 0.01), RUBBER, skip="Z")
    # The speaker: dark slats behind a frame.
    new.box((-0.18, -0.086, 0.04), (0.02, -0.08, 0.23), BLACK, skip="Y", wear=0)
    for slat in range(6):
        new.box((-0.175, -0.092, 0.055 + slat * 0.03), (0.015, -0.086, 0.07 + slat * 0.03), STEEL, skip="Y")
    # The dial glows warm, so the radio is found in the dark room.
    dial = new.glow("dial", WARM, 1.2, base=WARM)
    new.box((0.045, -0.086, 0.15), (0.18, -0.08, 0.22), WARM, dial, skip="Y", wear=0)
    new.box((0.1, -0.089, 0.15), (0.106, -0.086, 0.22), RED, skip="Y", wear=0)
    for x in (0.075, 0.15):
        new.turned((x, -0.08, 0.085), (x, -1, 0.085), [(0.026, 0), (0.022, 0.025), (0, 0.025)], BLACK, sides=10, wear=0.2)
    # A handle, and the aerial.
    new.pipe([(-0.15, 0, 0.26), (-0.15, 0, 0.3), (-0.12, 0, 0.32), (0.12, 0, 0.32), (0.15, 0, 0.3), (0.15, 0, 0.26)], 0.01, DARK, sides=6)
    new.tube((0.17, 0.05, 0.26), (0.17, 0.05, 0.29), 0.012, DARK, sides=6)
    new.tube((0.17, 0.05, 0.29), (0.1, 0.09, 0.74), 0.005, STEEL, sides=4, wear=0)
    new.save(reach=0.1, wear=0.6, grain=8.0)


barrier()
radio()
