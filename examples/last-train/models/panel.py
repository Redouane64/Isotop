# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes socket-panel.blend, the panel in the control room with the three sockets for the fuses.
Afterwards, import-models turns it into a .glb file.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/panel.py

The panel is 2.4 m wide, 0.4 m deep and 1.8 m high. Its origin is in the middle of its bottom,
and its front is -Y. Seen from the front, the sockets are red, yellow and blue from left to
right, 0.8 m apart: a cradle at the height 0.9 to 1 that a fuse stands on, a clamp above the
fuse, and a lamp at the height 1.7. The map draws the lamp that changes, in front of the dark
one here. The panel is a little larger than its shape in the map, which is inside of it.
"""

import sys

sys.dont_write_bytecode = True
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parts import BLUE, BRASS, BLACK, DARK, GREEN_PAINT, RED, STEEL, YELLOW, Model, darker  # noqa: E402

new = Model("socket-panel")
new.box((-1.21, -0.21, 0), (1.21, 0.21, 1.81), GREEN_PAINT, cut=(6, 1, 4))
# A plinth, a rim around the front and a cable duct on top.
new.box((-1.23, -0.23, 0), (1.23, 0.23, 0.12), DARK, cut=(6, 1, 1), skip="z")
for low, high in (((-1.21, -0.235, 1.75), (1.21, -0.21, 1.81)), ((-1.21, -0.235, 0.12), (1.21, -0.21, 0.18)),
                  ((-1.21, -0.235, 0.18), (-1.15, -0.21, 1.75)), ((1.15, -0.235, 0.18), (1.21, -0.21, 1.75))):
    new.box(low, high, STEEL, skip="Y")
new.box((-1.0, -0.12, 1.81), (1.0, 0.12, 1.9), DARK, cut=(4, 1, 1), skip="z")
for at, color in ((0.8, BLUE), (0, YELLOW), (-0.8, RED)):
    new.push((at, -0.21, 0))
    # A plate in the color of the fuse that belongs here.
    new.box((-0.3, -0.012, 0.3), (0.3, 0, 1.78), darker(color, 0.62), cut=(1, 1, 3), skip="Y", wear=0.5)
    new.box((-0.24, -0.02, 1.0), (0.24, -0.012, 1.62), BLACK, skip="Y", wear=0.2)
    # The cradle that the fuse stands on, with its contacts.
    new.box((-0.23, -0.37, 0.88), (0.23, -0.012, 1.005), STEEL, cut=(2, 2, 1), skip="Y")
    new.turned((0, -0.175, 1.005), (0, -0.175, 1.1), [(0.2, 0), (0.2, 0.025), (0.178, 0.025), (0.178, 0)], BRASS, sides=14, wear=0.3)
    new.box((-0.05, -0.36, 0.7), (0.05, -0.012, 0.88), DARK, skip="YZ")
    # The clamp that holds its top.
    new.box((-0.2, -0.3, 1.6), (0.2, -0.012, 1.63), STEEL, skip="Y")
    new.box((-0.2, -0.3, 1.5), (-0.185, -0.012, 1.6), BRASS, skip="YZ", wear=0.3)
    new.box((0.185, -0.3, 1.5), (0.2, -0.012, 1.6), BRASS, skip="YZ", wear=0.3)
    # The lamp: a dark lens in a frame. The map's own lamp is in front of it.
    new.box((-0.14, -0.05, 1.63), (0.14, -0.012, 1.79), DARK, skip="Y")
    new.box((-0.09, -0.056, 1.655), (0.09, -0.05, 1.745), darker(color, 0.35), skip="Y", wear=0)
    # A thick cable from the cradle down into the plinth.
    new.pipe([(0, -0.1, 0.72), (0, -0.14, 0.5), (0, -0.1, 0.3), (0, -0.03, 0.2)], 0.035, BLACK, sides=6, wear=0)
    new.pop()
new.save(reach=0.3, wear=0.8, grain=2.2)
