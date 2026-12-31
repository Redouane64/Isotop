#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi
"""Makes the sounds in this folder. Run it again after a change:

    python3 examples/test-level/sounds/make.py

It gives the same files every time, and needs nothing but Python.
"""

import math
import random
import struct
import wave
from pathlib import Path

RATE = 22050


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


def move_start():
    """A latch lets go, and a motor pulls up."""
    rumble = noise(1, 0.9)
    for i in range(int(RATE * 0.7)):
        time = i / RATE
        latch = tone(time, 190, 40) + 0.5 * tone(time, 1130, 60)
        turns = 45 * time + 40 * time * time
        motor = sum(math.sin(math.tau * turns * n) / n for n in (1, 2, 3, 5))
        swell = min(time / 0.15, 1) * (1 - time / 0.7)
        yield 0.6 * latch + swell * (0.35 * motor + 1.2 * next(rumble))


def move_stop():
    """Something heavy lands."""
    dust = noise(2, 0.8)
    for i in range(int(RATE * 0.5)):
        time = i / RATE
        thud = tone(time, 62, 9) + 0.6 * tone(time, 97, 14)
        ring = 0.25 * tone(time, 411, 18) + 0.15 * tone(time, 873, 25)
        yield thud + ring + 1.5 * next(dust) * math.exp(-30 * time)


def button():
    """A switch goes in and comes back."""
    hiss = noise(3, 0.3)
    for i in range(int(RATE * 0.16)):
        time = i / RATE
        sound = 0.0
        for start, hertz in ((0.0, 1500), (0.07, 2100)):
            if time >= start:
                sound += tone(time - start, hertz, 90)
                sound += next(hiss) * math.exp(-250 * (time - start))
        yield sound


def footstep():
    """A boot on stone: the heel, and then the sole."""
    dust = noise(8, 0.75)
    for i in range(int(RATE * 0.16)):
        time = i / RATE
        sound = 0.0
        for start, loudness in ((0.0, 1.0), (0.045, 0.5)):
            if time >= start:
                since = time - start
                sound += loudness * 0.6 * tone(since, 85, 45)
                sound += loudness * 2.0 * next(dust) * math.exp(-55 * since)
        yield sound


def shatter(seed, seconds, crack, parts, hertz, overtones, fade):
    """A crack, and then `parts` pieces that hit the floor, ever more quietly."""
    dice = random.Random(seed)
    hiss = noise(seed, crack)
    hits = [(0.0, 1.0, 1.0)]
    for _ in range(parts):
        start = dice.uniform(0.02, seconds * 0.75)
        loudness = dice.uniform(0.15, 0.5) * (1 - start / seconds)
        hits.append((start, loudness, dice.uniform(0.7, 1.5)))
    for i in range(int(RATE * seconds)):
        time = i / RATE
        sound = 2 * next(hiss) * math.exp(-18 * time)
        for start, loudness, pitch in hits:
            if start <= time < start + 8 / fade:
                for n in overtones:
                    ring = tone(time - start, hertz * pitch * n, fade * (0.5 + n / 2))
                    sound += loudness * ring / n
        yield sound


def save(name, samples, peak):
    """`peak` is from 0 to 1."""
    samples = list(samples)
    # Beginning and ending in silence, so that it does not click.
    edge = RATE // 500
    for i in range(edge):
        samples[i] *= i / edge
        samples[-1 - i] *= i / edge
    loudest = max(abs(sample) for sample in samples)
    numbers = [round(sample / loudest * peak * 32767) for sample in samples]
    with wave.open(str(Path(__file__).parent / f"{name}.wav"), "wb") as file:
        file.setnchannels(1)
        file.setsampwidth(2)
        file.setframerate(RATE)
        file.writeframes(struct.pack(f"<{len(numbers)}h", *numbers))


# The barge is heard every few seconds, so what moves stays in the background.
save("move-start", move_start(), 0.35)
save("move-stop", move_stop(), 0.35)
save("button", button(), 0.8)
save("footstep", footstep(), 0.3)
save("break-wood", shatter(4, 0.8, 0.6, 14, 210, (1, 2.3, 3.9), 45), 0.7)
save("break-glass", shatter(5, 1.0, 0.1, 40, 2300, (1, 1.52, 2.21), 28), 0.6)
save("break-metal", shatter(6, 1.1, 0.5, 9, 340, (1, 2.76, 5.4), 11), 0.6)
save("break-stone", shatter(7, 0.9, 0.85, 20, 95, (1, 1.7), 55), 0.7)
