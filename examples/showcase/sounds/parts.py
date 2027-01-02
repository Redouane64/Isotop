# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi
"""What the sounds of the examples are made of, and the ones that several of them have.

`make.py` beside this file and the one of `examples/last-train` use it. It writes nothing by
itself, and needs nothing but Python.
"""

import math
import random
import struct
import wave

RATE = 22050


def tone(time, hertz, fade):
    """A hum that dies away; `fade` is how many times faster than in a second."""
    return math.sin(math.tau * hertz * time) * math.exp(-fade * time)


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


def footstep(seed, hertz):
    """Someone moves: a soft swell, as of clothes, once for each step.

    It is the same on every floor, so it has no heel, no sole and no sound of a surface.
    """
    deep, high = band(seed, hertz, 500), band(seed + 1, 2 * hertz, 900)
    # How long it takes to swell, in seconds.
    rise = 0.075
    # What is higher than 800 hertz fades out, or it would hiss.
    follow = 1 - math.exp(-math.tau * 800 / RATE)
    dull, duller = 0.0, 0.0
    for index in range(int(RATE * 0.24)):
        time = index / RATE
        swell = math.sin(math.pi / 2 * min(time / rise, 1)) ** 2
        fall = max(time - rise, 0)
        sound = next(deep) * math.exp(-38 * fall) + 0.6 * next(high) * math.exp(-42 * fall)
        dull += (swell * sound - dull) * follow
        duller += (dull - duller) * follow
        yield duller


def step(seed, rise, seconds, tones=(), bands=()):
    """A soft foot on a floor. `tones` and `bands` are as for `struck`, from the moment when
    it is loudest, after `rise` seconds. Without a sharp beginning it stays in the background."""
    noises = [band(seed + n, part[0], part[3]) for n, part in enumerate(bands)]
    for index in range(int(RATE * seconds)):
        time = index / RATE
        swell = math.sin(math.pi / 2 * min(time / rise, 1)) ** 2
        fall = max(time - rise, 0)
        sound = 0.0
        for hertz, share, fade in tones:
            sound += share * tone(time, hertz, 0) * math.exp(-fade * fall)
        for noise, (_, share, fade, _) in zip(noises, bands):
            sound += share * next(noise) * math.exp(-fade * fall)
        yield swell * sound


def step_stone(seed, pitch):
    """A dull, short pat of a sole."""
    return step(
        seed,
        0.014,
        0.16,
        bands=[(260 * pitch, 0.9, 42, 260), (1150 * pitch, 0.35, 75, 900)],
    )


def step_metal(seed, pitch):
    """A plate that rings softly for a moment."""
    return step(
        seed,
        0.008,
        0.34,
        tones=[(313 * pitch, 0.5, 13), (547 * pitch, 0.45, 16), (871 * pitch, 0.3, 21)],
        bands=[(700 * pitch, 0.35, 60, 700)],
    )


def step_wood(seed, pitch):
    """A hollow knock of boards."""
    return step(
        seed,
        0.01,
        0.2,
        tones=[(126 * pitch, 0.7, 26), (203 * pitch, 0.8, 32)],
        bands=[(460 * pitch, 0.6, 45, 200)],
    )


def step_gravel(seed, pitch):
    """Many small stones that shift, one after the other."""
    dice = random.Random(seed)
    crumbs = [(dice.uniform(0.0, 0.17), dice.uniform(0.3, 1.0)) for _ in range(26)]
    low, high = band(seed + 1, 900 * pitch, 700), band(seed + 2, 2300 * pitch, 1400)
    for index in range(int(RATE * 0.26)):
        time = index / RATE
        loudness = 0.0
        for start, share in crumbs:
            since = time - start
            if since > 0:
                loudness += share * min(since / 0.002, 1) * math.exp(-130 * since)
        # The foot presses most in the middle.
        yield loudness * math.sin(math.pi * time / 0.26) * (next(low) + 0.55 * next(high))


def step_water(seed, pitch):
    """A leg that pushes through water, and a few bubbles."""
    dice = random.Random(seed)
    bubbles = [(dice.uniform(0.08, 0.3), dice.uniform(420, 800) * pitch) for _ in range(5)]
    deep, high = band(seed + 1, 330 * pitch, 260), band(seed + 2, 1300 * pitch, 800)
    for index in range(int(RATE * 0.44)):
        time = index / RATE
        sound = 0.9 * next(deep) + 0.4 * next(high) * min(time / 0.2, 1)
        sound *= math.sin(math.pi * (time / 0.44) ** 0.7) ** 2
        for start, hertz in bubbles:
            since = time - start
            if since > 0:
                sound += 0.3 * min(since / 0.004, 1) * drop(since, hertz, 45)
        yield sound


# One for each foot of a runner, and a quieter one for walking: the ending of its name, how
# high and how loud it is.
FEET = (("", 1.0, 1.0), ("-right", 1.09, 0.97), ("-walk", 0.93, 0.62))
# How loud steps are on each surface, so that none stands out: short or high ones sound
# quieter or louder than their highest point says.
STEPS = {
    "stone": (step_stone, 700, 0.024),
    "metal": (step_metal, 710, 0.019),
    "wood": (step_wood, 720, 0.028),
    "gravel": (step_gravel, 730, 0.02),
    "water": (step_water, 740, 0.024),
}


def save_steps(folder, surfaces):
    """`footstep-metal`, `footstep-metal-right` and so on, for `surfaces/metal.toml`."""
    for surface in surfaces:
        make, seed, peak = STEPS[surface]
        for number, (ending, pitch, share) in enumerate(FEET):
            sound = make(seed * 10 + 7 * number, pitch)
            save(folder, f"footstep-{surface}{ending}", sound, peak * share)


def drop(since, hertz, fade):
    """A bubble that closes: its note rises while it dies away."""
    return math.sin(math.tau * hertz * (since + 4 * since * since)) * math.exp(-fade * since)


def drip(hertz, second):
    """A drop falls into a puddle. `second` is when a smaller one follows, in seconds."""
    for index in range(int(RATE * 0.4)):
        time = index / RATE
        sound = min(time / 0.002, 1) * drop(time, hertz, 24)
        since = time - second
        if since > 0:
            sound += 0.35 * min(since / 0.002, 1) * drop(since, hertz * 1.32, 30)
        yield sound


def endless(seconds, *noises):
    """Noises that go on, each with how loud it is, without a seam where they repeat.

    What would come after the end fades out over the beginning.
    """
    length, seam = int(RATE * seconds), RATE
    samples = [sum(share * next(noise) for noise, share in noises) for _ in range(length + seam)]
    for index in range(seam):
        turn = math.pi / 2 * index / seam
        # Two different noises are as loud as one in between, with these.
        after = samples[length + index]
        samples[index] = math.sin(turn) * samples[index] + math.cos(turn) * after
    return samples[:length]


def waves(seconds, time, hertz):
    """A tone of about this pitch that fits into the time a whole number of times."""
    return math.sin(math.tau * round(hertz * seconds) * time / seconds)


def hum(seed, seconds, hertz, beat, air):
    """A fan. `beat` is how often in a second a blade comes past, and `air` the pitch of its
    draught."""
    low, high = band(seed, air, air), band(seed + 1, 2.2 * air, 2 * air)
    draught = endless(seconds, (low, 1.0), (high, 0.3))
    # How loud each multiple of its pitch is.
    parts = ((1, 0.35), (2, 0.28), (3, 0.11), (5, 0.035))
    for index, blow in enumerate(draught):
        time = index / RATE
        motor = sum(share * waves(seconds, time, hertz * n) for n, share in parts)
        yield motor + blow * (0.75 + 0.25 * waves(seconds, time, beat))


def save(folder, name, samples, peak, repeats=False):
    """`peak` is from 0 to 1. What `repeats` has no silence at its ends."""
    samples = list(samples)
    if not repeats:
        # Beginning and ending in silence, so that it does not click.
        edge = RATE // 500
        for i in range(edge):
            samples[i] *= i / edge
            samples[-1 - i] *= i / edge
    loudest = max(abs(sample) for sample in samples)
    numbers = [round(sample / loudest * peak * 32767) for sample in samples]
    with wave.open(str(folder / f"{name}.wav"), "wb") as file:
        file.setnchannels(1)
        file.setsampwidth(2)
        file.setframerate(RATE)
        file.writeframes(struct.pack(f"<{len(numbers)}h", *numbers))
