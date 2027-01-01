# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes what stands beside the track: signal.blend, switch-stand.blend and crossing-light.blend.
Afterwards, import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/signals.py

All three have their origin where the post stands, and their front is -Y.
- The signal is 3.4 m high. Its head holds the map's box, and the two lamps of the map sit on
  its front below the two hoods: red at the height 2.7 to 2.94, green at 3.06 to 3.3.
- The stand of the track switch is 1.5 m high: a post, a box at the height 0.9 to 1.1 and a
  handle above it, around the shapes that the map gives the lever.
- The light of a crossing is 2.6 m high: a post with a striped cross, two lamps 0.44 m apart
  at the height 2.12 and a bell on top. The lenses are dark: the map draws the lamps that blink.
"""

import sys

sys.dont_write_bytecode = True
from math import cos, pi, sin
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parts import *  # noqa: E402, F403


def base(new, wide=0.16):
    new.box((-wide, -wide, 0), (wide, wide, 0.04), DARK)
    new.turned((0, 0, 0.04), (0, 0, 1), [(0.1, 0), (0.09, 0.16), (0.06, 0.2)], DARK, sides=8)


def signal():
    new = Model("signal")
    base(new)
    new.box((-0.055, -0.055, 0.04), (0.055, 0.055, 2.59), STEEL, cut=(1, 1, 4), skip="zZ")
    # A few rungs at the back, to reach the lamps.
    for rung in range(6):
        new.box((-0.18, 0.055, 0.6 + rung * 0.35), (0.18, 0.08, 0.63 + rung * 0.35), DARK)
    # The head, and a black board behind it so that the lamps stand out.
    new.box((-0.21, -0.11, 2.59), (0.21, 0.11, 3.42), BLACK, cut=(1, 1, 2), wear=0.5)
    new.box((-0.3, 0.11, 2.52), (0.3, 0.13, 3.5), BLACK, wear=0.5)
    for low, color in ((2.7, RED), (3.06, GREEN)):
        # A dark lens, and a hood above the lamp that the map puts in front of it.
        new.box((-0.12, -0.115, low), (0.12, -0.11, low + 0.24), darker(color, 0.25), skip="Y", wear=0)
        new.box((-0.15, -0.34, low + 0.25), (0.15, -0.11, low + 0.27), DARK, skip="Y")
        for x in (-0.15, 0.13):
            new.face([(x, -0.11, low + 0.06), (x, -0.11, low + 0.25), (x, -0.34, low + 0.25)], DARK)
            new.face([(x + 0.02, -0.11, low + 0.06), (x + 0.02, -0.34, low + 0.25), (x + 0.02, -0.11, low + 0.25)], DARK)
    new.save(reach=0.3, wear=0.9, grain=2.5)


def stand():
    new = Model("switch-stand")
    base(new, 0.2)
    new.box((-0.055, -0.055, 0.04), (0.055, 0.055, 0.89), STEEL, cut=(1, 1, 2), skip="zZ")
    new.box((-0.21, -0.21, 0.89), (0.21, 0.21, 1.11), ORANGE)
    for turn in range(4):
        new.push(turn=turn * 90)
        new.stripes((-0.21, -0.213, 0.89), (0.42, 0, 0), (0, 0, 0.22), 0.11)
        new.pop()
    # The handle, with a weight that keeps it where it was thrown.
    new.box((-0.045, -0.045, 1.11), (0.045, 0.045, 1.46), STEEL, skip="z")
    new.tube((0, 0, 1.44), (0, 0, 1.52), 0.06, BLACK, sides=8, wear=0.2)
    new.tube((0.21, 0, 1.0), (0.42, 0, 1.0), 0.03, STEEL, sides=6)
    new.tube((0.42, 0, 0.9), (0.42, 0, 1.1), 0.09, DARK, sides=10)
    new.save(reach=0.25, wear=0.9, grain=3.0)


def crossing():
    new = Model("crossing-light")
    base(new)
    new.box((-0.055, -0.055, 0.04), (0.055, 0.055, 2.3), STEEL, cut=(1, 1, 4), skip="zZ")
    # The cross, in the colors of what moves.
    for lean in (-35, 35):
        new.push((0, -0.06 - (0.012 if lean > 0 else 0), 1.55), lean, "Y")
        new.box((-0.5, -0.012, -0.06), (0.5, 0, 0.06), ORANGE)
        new.stripes((-0.5, -0.0135, -0.06), (1.0, 0, 0), (0, 0, 0.12), 0.12)
        new.pop()
    # A bar with the two lamps, each with a dark lens and a hood around it.
    new.box((-0.36, -0.03, 2.07), (0.36, 0.03, 2.17), DARK)
    for x in (-0.22, 0.22):
        new.turned((x, 0.04, 2.12), (x, -1, 2.12), [(0, 0), (0.14, 0), (0.14, 0.2), (0.125, 0.2), (0.125, 0.11), (0, 0.11)], BLACK, sides=12, wear=0.4)
        new.turned((x, -0.071, 2.12), (x, -1, 2.12), [(0.1, 0), (0, 0.002)], darker(ORANGE, 0.3), sides=12, wear=0)
    # The bell.
    new.tube((0, 0, 2.3), (0, 0, 2.42), 0.02, DARK, sides=6)
    new.turned((0, 0, 2.38), (0, 0, 1), [(0.11, 0), (0.1, 0.1), (0.06, 0.17), (0, 0.19)], BRASS, sides=12, wear=0.5)
    new.box((-0.13, -0.015, 2.42), (-0.1, 0.015, 2.46), DARK)
    new.save(reach=0.25, wear=0.9, grain=3.0)


signal()
stand()
crossing()
