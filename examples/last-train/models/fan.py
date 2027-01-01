# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes the fan as two models, so that the blades can turn: fan-frame.blend and fan-blades.blend.
Afterwards, import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/fan.py

Both have their origin in the middle of the hub, and the air goes along -Y. The blades are
1.04 m across and the frame 1.1 m. Orange and black blades say that they move.
"""

import sys

sys.dont_write_bytecode = True
from math import cos, pi, sin
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parts import *  # noqa: E402, F403


def blades():
    new = Model("fan-blades")
    new.turned((0, 0.07, 0), (0, -1, 0), [(0, 0), (0.12, 0), (0.12, 0.14), (0.07, 0.2), (0, 0.22)], DARK, sides=12)
    for blade in range(5):
        new.push(turn=blade * 72, axis="Y")
        new.push(turn=32, axis="Z")
        new.box((-0.09, -0.008, 0.1), (0.09, 0.008, 0.4), BLACK, cut=(1, 1, 2), skip="zZ", wear=0.5)
        new.box((-0.09, -0.008, 0.4), (0.09, 0.008, 0.52), ORANGE, skip="z", wear=0.5)
        new.pop()
        new.pop()
    new.save(reach=0.15, floor=None, wear=0.7, grain=5.0)


def frame():
    new = Model("fan-frame")
    # The ring around the blades.
    new.turned((0, 0.12, 0), (0, -1, 0), [(0.535, 0), (0.55, 0), (0.55, 0.24), (0.535, 0.24), (0.535, 0)], STEEL, sides=20)
    # A square flange to bolt it into a duct.
    for turn in range(4):
        new.push(turn=turn * 90, axis="Y")
        new.box((-0.55, -0.02, 0.5), (0.55, 0.02, 0.55), DARK)
        new.box((0.38, -0.02, 0.38), (0.55, 0.02, 0.5), DARK, skip="Z")
        # A strut from the ring to the motor behind the blades.
        new.box((-0.02, 0.09, 0.1), (0.02, 0.12, 0.54), STEEL, skip="zZ")
        new.pop()
    new.turned((0, 0.08, 0), (0, 1, 0), [(0, 0), (0.1, 0), (0.1, 0.14), (0.06, 0.18), (0, 0.18)], GREEN_PAINT, sides=10)
    new.save(reach=0.2, floor=None, wear=1.0, grain=4.0)


blades()
frame()
