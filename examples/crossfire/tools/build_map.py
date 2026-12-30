"""Clean up static boxes from the Crossfire conversion. Write the map to stdout.

Run with a source .map path. Review the diff before replacing maps/start.map.
Only the converter's unrotated box syntax is handled here. Isotope still
validates and compiles the finished map.
"""
import math
import sys
from pathlib import Path


def overlaps(a, b):
    return (a[0] < b[3] and a[3] > b[0] and a[1] < b[4] and a[4] > b[1]
            and a[2] < b[5] and a[5] > b[2])


def subtract(box, cover):
    """Peel off the slabs outside cover. Tiled UVs stay in world space."""
    if not overlaps(box, cover):
        return [box]
    middle = box.copy()
    pieces = []
    for axis in range(3):
        high = axis + 3
        if middle[axis] < cover[axis]:
            slab = middle.copy()
            slab[high] = cover[axis]
            middle[axis] = cover[axis]
            pieces.append(slab)
        if middle[high] > cover[high]:
            slab = middle.copy()
            slab[axis] = cover[high]
            middle[high] = cover[high]
            pieces.append(slab)
    return pieces


def position(values):
    return ' '.join(str(int(v)) if v.is_integer() else str(v) for v in values)


def split_boxes(lines):
    output = [[line] for line in lines]
    boxes = []
    for index, line in enumerate(lines):
        words = line.split()
        if words[:2] != ['box', 'min'] or {'turn', 'pitch', 'roll', 'entity'}.intersection(words):
            continue
        bounds = list(map(float, words[2:5] + words[6:9]))
        volume = math.prod(bounds[i + 3] - bounds[i] for i in range(3))
        # Give labels and fitted panels precedence. Prefer continuous walls over their
        # overlapping scraps, which often have a different texture offset.
        priority = 0 if words[10] in {'m29', 'm35', 'm37'} else 1
        boxes.append(('fit' not in words, priority, -volume, index, bounds))

    covers = []
    for _, _, _, index, bounds in sorted(boxes):
        pieces = [bounds]
        for cover in covers:
            if not overlaps(bounds, cover):
                continue
            if not any(a == b for a, b in zip(bounds, cover)):
                continue
            pieces = [part for piece in pieces for part in subtract(piece, cover)]
        if pieces != [bounds]:
            paint = lines[index].split('texture ', 1)[1]
            output[index] = [
                f'box min {position(piece[:3])}  max {position(piece[3:])}  texture {paint}'
                for piece in pieces
            ]
        covers.extend(pieces)
    return [line for group in output for line in group]


def build(lines):
    # A cut can expose another shared plane. Each pass removes overlapping
    # volume and only introduces coordinates from the input.
    while True:
        result = split_boxes(lines)
        if result == lines:
            return result
        lines = result


if __name__ == '__main__':
    source = Path(sys.argv[1]).read_text().splitlines()
    print('\n'.join(build(source)))
