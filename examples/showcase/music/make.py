#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes the music of this project: slow chords that repeat without a seam.

It needs ffmpeg with libvorbis.
"""

import math
import struct
import subprocess
from pathlib import Path

RATE = 32000
SECONDS = 24
# Half tones above a low A, for six seconds each.
CHORDS = [(0, 7, 12, 15), (-4, 8, 12, 15), (-7, 5, 8, 17), (-2, 5, 10, 14)]
LENGTH = SECONDS / len(CHORDS)


def sample(time, side):
    total = 0
    for i, chord in enumerate(CHORDS):
        # Each fades over the next, and the last one over the first.
        away = abs((time - (i + 0.5) * LENGTH + SECONDS / 2) % SECONDS - SECONDS / 2)
        loudness = max(0, min(1, (LENGTH * 0.75 - away) / (LENGTH * 0.5)))
        if loudness == 0:
            continue
        for n, tone in enumerate(chord):
            # Whole waves in the length of the piece, so that its end fits its beginning.
            hertz = round(55 * 2 ** (tone / 12) * SECONDS) / SECONDS
            near = 1 + 0.4 * side * (-1) ** n
            swell = 1 + 0.3 * math.sin(math.tau * time * (n + 2) / SECONDS + n)
            wave = sum(math.sin(math.tau * hertz * k * time) / k**2 for k in (1, 2, 3))
            total += loudness**2 * near * swell * wave / (n + 1)
    return total


samples = [sample(i / RATE, side) for i in range(RATE * SECONDS) for side in (-1, 1)]
loudest = max(map(abs, samples))
raw = struct.pack(f"<{len(samples)}h", *(round(s / loudest * 0.6 * 32767) for s in samples))
output = Path(__file__).parent / "theme.ogg"
command = f"ffmpeg -loglevel error -y -f s16le -ar {RATE} -ac 2 -i - -c:a libvorbis -q:a 1 -bitexact"
subprocess.run([*command.split(), str(output)], input=raw, check=True)
