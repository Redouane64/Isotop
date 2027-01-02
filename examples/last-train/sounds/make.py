#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi
"""Makes the sounds in this folder. Run it again after a change:

    python3 examples/last-train/sounds/make.py

It gives the same files every time, and needs nothing but Python and `parts.py` of
`examples/showcase`. The map and the files in `surfaces` say where each is heard.
"""

import math
import random
import sys
from pathlib import Path

HERE = Path(__file__).parent
# Without a folder of compiled files between the sounds.
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parents[1] / "showcase" / "sounds"))

from parts import RATE, band, button, drip, drop, endless, footstep, hum  # noqa: E402
from parts import move_start, move_stop, save, save_steps, waves  # noqa: E402


def rain(seconds):
    """Rain on a wide yard, and a low wind that comes and goes."""
    patter = endless(seconds, (band(400, 1500, 1500), 1.0), (band(401, 600, 500), 0.5))
    wind = endless(seconds, (band(402, 170, 120), 1.0), (band(403, 320, 120), 0.35))
    follow = 1 - math.exp(-math.tau * 2200 / RATE)
    dull = 0.0
    # From how it is at the end, or the beginning would not fit to it.
    for drops in patter[-RATE // 100 :]:
        dull += (drops - dull) * follow
    for index, (drops, gust) in enumerate(zip(patter, wind)):
        time = index / RATE
        # What is high would hiss.
        dull += (drops - dull) * follow
        swell = 0.6 + 0.25 * waves(seconds, time, 0.1) + 0.15 * waves(seconds, time + 2, 0.3)
        yield 0.55 * dull + 1.1 * swell * gust


def room(seconds):
    """The air of a large empty hall, and a distant transformer."""
    air = endless(seconds, (band(410, 110, 70), 1.0), (band(411, 240, 160), 0.5))
    for index, still in enumerate(air):
        time = index / RATE
        mains = waves(seconds, time, 100) + 0.4 * waves(seconds, time, 200)
        yield still + 0.12 * mains


def underwater(seconds):
    """Water presses on the ears and rolls past, with a bubble now and then."""
    samples = endless(seconds, (band(420, 130, 90), 1.0), (band(421, 300, 130), 0.45))
    dice = random.Random(422)
    for _ in range(9):
        start = dice.randrange(len(samples))
        hertz = dice.uniform(260, 480)
        for index in range(RATE // 5):
            time = index / RATE
            # One at the end goes on at the beginning.
            place = (start + index) % len(samples)
            samples[place] += 0.5 * min(time / 0.01, 1) * drop(time, hertz, 28)
    return samples


# What goes on. The map makes it quieter still.
save(HERE, "hum-vent", hum(430, 5, 147, 13, 520), 0.25, repeats=True)
save(HERE, "hum-shaft", hum(440, 6, 73, 5, 240), 0.25, repeats=True)
save(HERE, "rain", rain(10), 0.25, repeats=True)
save(HERE, "room", room(8), 0.25, repeats=True)
save(HERE, "underwater", underwater(6), 0.25, repeats=True)

# Drops in the bunker and the tunnels.
save(HERE, "drip-1", drip(880, 0.13), 0.06)
save(HERE, "drip-2", drip(610, 0.19), 0.06)
save(HERE, "drip-3", drip(1130, 0.09), 0.05)

# What the engine plays by itself. The train and the doors are heard all over the yard.
save(HERE, "move-start", move_start(), 0.2)
save(HERE, "move-stop", move_stop(), 0.16)
save(HERE, "button", button(), 0.3)

# Steps are heard three times a second, so they stay far behind everything else. These are
# for what has no surface of its own, such as glass.
save(HERE, "footstep", footstep(600, 420), 0.021)
save(HERE, "footstep-right", footstep(640, 460), 0.0205)
save(HERE, "footstep-walk", footstep(680, 380), 0.013)
save_steps(HERE, ("stone", "metal", "wood", "gravel", "water"))
