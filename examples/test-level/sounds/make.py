#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi
"""Makes the sounds in this folder, and those of `examples/crossfire`. Run it again after a change:

    python3 examples/test-level/sounds/make.py

It gives the same files every time, and needs nothing but Python.
"""

import math
import random
import struct
import wave
from pathlib import Path

RATE = 22050
TEST_LEVEL = Path(__file__).parent
CROSSFIRE = TEST_LEVEL.parents[1] / "crossfire" / "sounds"


def tone(time, hertz, fade):
    """A hum that dies away; `fade` is how many times faster than in a second."""
    return math.sin(math.tau * hertz * time) * math.exp(-fade * time)


def noise(seed, softness):
    """Hiss, duller the closer `softness` is to 1."""
    dice = random.Random(seed)
    value = 0.0
    while True:
        value += (dice.uniform(-1, 1) - value) * (1 - softness)
        yield value


def band(seed, hertz, width):
    """Noise around one pitch. The narrower it is, the more it sounds like a note."""
    dice = random.Random(seed)
    shrink = math.exp(-math.pi * width / RATE)
    turn = 2 * shrink * math.cos(math.tau * hertz / RATE)
    square = shrink * shrink
    # As loud as other noise, whatever the pitch and the width.
    scale = math.sqrt((1 - square) / 2)
    last, before = 0.0, 0.0
    fresh, stale = 0.0, 0.0
    while True:
        push = dice.gauss(0, 1)
        # Without what is far below the pitch, which would only rumble.
        value = turn * last - square * before + scale * (push - stale)
        before, last = last, value
        stale, fresh = fresh, push
        yield value


def struck(seed, seconds, hits, tones=(), bands=(), drive=1.0):
    """Things that are hit, and what each of them sounds like.

    Each of `hits` is when, how loud and how high. Each of `tones` is its pitch, how loud and
    how fast it dies away. `bands` are the same for noise, with its width at the end. A higher
    `drive` squeezes loud moments together, as a bang does.
    """
    rattles = [band(seed + n, part[0], part[3]) for n, part in enumerate(bands)]
    # What is this much quieter than at first can no longer be heard.
    silent = 9
    for index in range(int(RATE * seconds)):
        time = index / RATE
        noises = [next(rattle) for rattle in rattles]
        sound = 0.0
        for start, loudness, pitch in hits:
            since = time - start
            if since < 0:
                continue
            # Even the hardest hit takes a moment, or it would click.
            rise = min(since / 0.001, 1)
            for hertz, share, fade in tones:
                if fade * since < silent:
                    sound += rise * loudness * share * tone(since, hertz * pitch, fade)
            for value, (_, share, fade, _) in zip(noises, bands):
                if fade * since < silent:
                    sound += rise * loudness * share * value * math.exp(-fade * since)
        yield math.tanh(drive * sound)


def debris(seed, seconds, parts, quietest, loudest, pitches):
    """The first blow, and then `parts` pieces that hit the floor, ever more quietly."""
    dice = random.Random(seed)
    hits = [(0.0, 1.0, 1.0)]
    for _ in range(parts):
        start = dice.uniform(0.015, seconds * 0.75)
        loudness = dice.uniform(quietest, loudest) * (1 - start / seconds)
        hits.append((start, loudness, dice.uniform(pitches[0], pitches[1])))
    return hits


def move_start():
    """A brake lets go with a clank, and heavy machinery begins to roll."""
    clank = struck(
        30,
        0.7,
        [(0.0, 1.0, 1.0), (0.09, 0.5, 0.9)],
        tones=[(155, 0.9, 14), (553, 0.3, 22), (1170, 0.2, 30)],
        bands=[(400, 0.5, 40, 500)],
    )
    deep, middle, scrape = band(33, 57, 25), band(34, 150, 60), band(35, 650, 500)
    for index, blow in enumerate(clank):
        time = index / RATE
        swell = min(time / 0.12, 1) * min((0.7 - time) / 0.25, 1)
        # The wheels turn over the joints of the rail.
        shake = 0.75 + 0.25 * math.sin(math.tau * 11 * time)
        roll = 0.5 * next(deep) + 0.5 * next(middle) + 0.3 * next(scrape)
        yield blow + swell * shake * roll


def move_stop():
    """Something heavy lands in its frame, and settles."""
    return struck(
        40,
        0.53,
        [(0.0, 0.25, 1.1), (0.05, 1.0, 1.0), (0.17, 0.35, 0.95), (0.28, 0.22, 0.9)],
        tones=[(48, 1.0, 9), (79, 0.8, 10), (140, 0.6, 14), (420, 0.12, 20), (762, 0.12, 22)],
        bands=[(300, 0.6, 14, 400), (1000, 0.45, 20, 1200)],
        drive=0.9,
    )


def button():
    """A key goes down, catches, and a small light chirps."""
    keys = struck(
        50,
        0.36,
        [(0.0, 0.5, 1.1), (0.12, 1.0, 1.0)],
        tones=[(180, 0.8, 45), (262, 0.6, 50)],
        bands=[(1500, 0.35, 160, 2500)],
    )
    for index, key in enumerate(keys):
        time = index / RATE
        chirp = 0.0
        for start in (0.13, 0.25):
            since = time - start
            if 0 <= since < 0.1:
                chirp += math.sin(math.tau * 3530 * since) * math.sin(math.pi * since / 0.1)
        yield key + 0.13 * chirp


def refused():
    """A dull knock, and a buzzer that says no."""
    knock = struck(55, 0.35, [(0.0, 1.0, 1.0)], tones=[(197, 0.8, 35), (231, 0.5, 40)])
    # How loud each multiple of the buzzer's 120 hertz is.
    parts = ((2, 0.25), (4, 0.35), (5, 0.6), (6, 0.55), (10, 0.4), (12, 0.8), (13, 0.3))
    for index, blow in enumerate(knock):
        time = index / RATE
        buzz = sum(share * math.sin(math.tau * 120 * n * time + n * n) for n, share in parts)
        yield blow + 0.35 * min(time / 0.01, 1) * min((0.35 - time) / 0.03, 1) * buzz


def footstep(seed, hertz, crispness):
    """A shoe on concrete: the heel comes down softly, and the sole rolls off.

    It is only noise. Anything that rings makes steps sound like a drum.
    """
    parts = [
        (band(seed, hertz, 260), 1.0, 75),
        (band(seed + 1, 2.2 * hertz, 600), 0.6, 85),
        (band(seed + 2, 1500, 1400), 0.35 * crispness, 110),
    ]
    for index in range(int(RATE * 0.2)):
        time = index / RATE
        noises = [next(part[0]) for part in parts]
        sound = 0.0
        # When each part of the shoe comes down, how loud, and how long that takes.
        for start, loudness, press in ((0.0, 1.0, 0.012), (0.07, 0.3, 0.025)):
            since = time - start
            if since < 0:
                continue
            swell = math.sin(math.pi / 2 * min(since / press, 1)) ** 2
            for value, (_, share, fade) in zip(noises, parts):
                sound += loudness * swell * share * value * math.exp(-fade * max(since - press, 0))
        yield sound


def break_wood():
    """Boards crack and splinter, and tumble down."""
    return struck(
        60,
        0.65,
        debris(4, 0.65, 13, 0.3, 0.8, (0.7, 1.5)),
        tones=[(77, 0.7, 16), (107, 0.9, 18), (209, 0.4, 35), (428, 0.25, 50)],
        bands=[(300, 0.5, 35, 350), (1100, 0.55, 45, 1200), (3200, 0.45, 60, 2500)],
        drive=1.0,
    )


def break_glass():
    """A pane bursts, and its pieces ring on the floor."""
    return struck(
        65,
        0.9,
        debris(5, 0.9, 45, 0.25, 0.7, (0.6, 1.7)),
        tones=[(2021, 0.5, 30), (2689, 0.35, 34), (3529, 0.3, 40), (976, 0.2, 45)],
        bands=[(1900, 0.5, 60, 1800), (3600, 0.35, 90, 2500)],
    )


def break_metal():
    """Sheet metal tears, and clatters."""
    return struck(
        70,
        0.85,
        debris(6, 0.85, 10, 0.1, 0.35, (0.75, 1.4)),
        tones=[(590, 0.6, 9), (955, 0.5, 11), (1199, 0.45, 13), (1545, 0.35, 16), (2232, 0.3, 22)],
        bands=[(1200, 0.7, 22, 1200), (2800, 0.7, 26, 2200)],
        drive=1.0,
    )


def break_stone():
    """A wall gives way, and rubble rolls."""
    return struck(
        75,
        0.9,
        debris(7, 0.9, 22, 0.2, 0.7, (0.7, 1.4)),
        tones=[(99, 0.5, 20), (150, 0.6, 24), (216, 0.5, 30)],
        bands=[(200, 0.6, 22, 200), (450, 0.6, 28, 500), (1100, 0.4, 35, 1000)],
        drive=0.8,
    )


def knock():
    """Knuckles on a board that holds."""
    return struck(
        80,
        0.3,
        [(0.0, 0.7, 1.0), (0.02, 1.0, 0.97), (0.16, 0.2, 1.05)],
        tones=[(261, 0.5, 30), (377, 0.6, 32), (435, 0.7, 34), (1100, 0.4, 55)],
        bands=[(400, 0.4, 45, 400), (1300, 0.3, 80, 1200)],
    )


def knock_glass(seconds=0.45):
    """Knuckles on a large window: the pane booms, rings a little and shakes in its frame."""
    return struck(
        200,
        seconds,
        [(0.0, 1.0, 1.0), (0.045, 0.12, 1.02), (0.075, 0.06, 0.98)],
        tones=[
            (142, 0.7, 24),
            (231, 0.55, 28),
            (612, 0.32, 32),
            (987, 0.28, 36),
            (1530, 0.22, 42),
            (2380, 0.14, 50),
        ],
        bands=[(500, 0.35, 110, 600), (2600, 0.18, 170, 2000)],
    )


def crack_glass():
    """The same knock, and cracks that run through the pane."""
    cracks = struck(
        220,
        0.55,
        [
            (0.012, 1.0, 1.0),
            (0.03, 0.6, 1.25),
            (0.055, 0.4, 0.85),
            (0.1, 0.25, 1.4),
            (0.19, 0.12, 1.15),
        ],
        tones=[(2480, 0.4, 45), (3530, 0.3, 55), (4450, 0.25, 60)],
        bands=[(3200, 0.7, 140, 2500)],
    )
    for blow, crack in zip(knock_glass(0.55), cracks):
        yield blow + 0.55 * crack


def pistol_shot():
    """A sharp bang, and its echo from the walls."""
    return struck(
        90,
        0.55,
        [(0.0, 1.0, 1.0), (0.03, 0.7, 1.0), (0.16, 0.45, 1.0)],
        tones=[(62, 1.2, 18), (88, 0.7, 20)],
        bands=[
            (350, 0.8, 14, 400),
            (850, 1.0, 13, 900),
            (1650, 0.8, 16, 1500),
            (4000, 0.6, 70, 4000),
        ],
        drive=1.0,
    )


def shotgun_shot():
    """A deep bang that rolls away."""
    return struck(
        95,
        1.0,
        [(0.0, 1.0, 1.0), (0.05, 0.6, 1.0), (0.17, 0.5, 1.0)],
        tones=[(50, 0.8, 9), (84, 0.8, 10)],
        bands=[(140, 1.3, 7, 110), (300, 0.8, 7, 300), (750, 1.0, 8, 700), (2200, 0.8, 13, 2500)],
        drive=0.9,
    )


def explosion():
    """A blast, and the fire and earth that it throws up."""
    return struck(
        100,
        1.6,
        [(0.0, 1.0, 1.0), (0.12, 0.6, 1.0), (0.33, 0.9, 1.0), (0.62, 0.35, 1.0)],
        tones=[(49, 0.8, 5)],
        bands=[(99, 1.4, 4, 80), (200, 0.9, 4.5, 180), (450, 1.0, 5, 450), (1500, 0.9, 7, 1800)],
        drive=0.8,
    )


def swish(seed, seconds, hertz, crest):
    """Something moves fast through the air, and is closest at `crest`, from 0 to 1."""
    deep, middle = band(seed, hertz, 90), band(seed + 1, hertz * 2, 250)
    high = band(seed + 2, hertz * 6, 900)
    for index in range(int(RATE * seconds)):
        along = index / RATE / seconds
        swell = math.sin(math.pi * along ** (math.log(0.5) / math.log(crest))) ** 2
        # The high part comes and goes faster, so that it does not hiss.
        yield swell * (0.8 * next(deep) + 0.45 * next(middle) + 0.6 * swell * next(high))


def metal(seed, seconds, hits):
    """Parts of a weapon click against each other. Each hit is when, how loud and how high."""
    return struck(
        seed,
        seconds,
        hits,
        tones=[(1450, 0.35, 60), (2650, 0.35, 70), (3500, 0.25, 80)],
        bands=[(1500, 0.5, 80, 1200), (3300, 0.7, 90, 2200)],
    )


def save(name, samples, peak, folders=(TEST_LEVEL,)):
    """`peak` is from 0 to 1."""
    samples = list(samples)
    # Beginning and ending in silence, so that it does not click.
    edge = RATE // 500
    for i in range(edge):
        samples[i] *= i / edge
        samples[-1 - i] *= i / edge
    loudest = max(abs(sample) for sample in samples)
    numbers = [round(sample / loudest * peak * 32767) for sample in samples]
    for folder in folders:
        with wave.open(str(folder / f"{name}.wav"), "wb") as file:
            file.setnchannels(1)
            file.setsampwidth(2)
            file.setframerate(RATE)
            file.writeframes(struct.pack(f"<{len(numbers)}h", *numbers))


BOTH = (TEST_LEVEL, CROSSFIRE)

# The barge is heard every few seconds, so what moves stays in the background.
save("move-start", move_start(), 0.35, BOTH)
save("move-stop", move_stop(), 0.25, BOTH)
save("button", button(), 0.6, BOTH)
# One for each foot of a runner, and a quieter one for walking.
save("footstep", footstep(300, 240, 1.0), 0.24, BOTH)
save("footstep-right", footstep(340, 265, 0.85), 0.35, BOTH)
save("footstep-walk", footstep(380, 215, 0.5), 0.13, BOTH)
save("break-wood", break_wood(), 0.5, BOTH)
save("break-glass", break_glass(), 0.4, BOTH)
save("break-metal", break_metal(), 0.4, BOTH)
save("break-stone", break_stone(), 0.45, BOTH)
save("knock", knock(), 0.4, (CROSSFIRE,))
save("knock-glass", knock_glass(), 0.4, (CROSSFIRE,))
save("crack-glass", crack_glass(), 0.45, (CROSSFIRE,))
save("refused", refused(), 0.35, (CROSSFIRE,))
save("pistol-shot", pistol_shot(), 0.4)
save("shotgun-shot", shotgun_shot(), 0.45)
save("explosion", explosion(), 0.5)
save("swing", swish(110, 0.34, 196, 0.5), 0.35)
save("throw", swish(115, 0.38, 150, 0.4), 0.3)
save("click", metal(120, 0.12, [(0.0, 1, 1.4)]), 0.35)
# The magazine goes out and in, and the slide jumps forward.
save(
    "pistol-reload",
    metal(
        125,
        1.3,
        [
            (0.1, 0.35, 0.9),
            (0.18, 0.7, 1.1),
            (0.66, 0.4, 0.7),
            (0.72, 1, 0.6),
            (1.08, 0.5, 1.2),
            (1.16, 0.9, 1.0),
        ],
    ),
    0.4,
)
# Three shells, and then the pump.
save(
    "shotgun-reload",
    metal(
        130,
        2.2,
        [
            (0.2, 0.25, 0.9),
            (0.28, 0.5, 1.1),
            (0.7, 0.25, 0.9),
            (0.78, 0.5, 1.15),
            (1.2, 0.25, 0.9),
            (1.28, 0.5, 1.05),
            (1.68, 0.5, 0.8),
            (1.74, 0.8, 0.7),
            (1.99, 1, 0.8),
        ],
    ),
    0.4,
)
