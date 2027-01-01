# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes the pictures of the tests, with Pillow: python3 make.py

Each is 17 x 9 pixels: red on the left and blue on the right, or dark and light."""

import os

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))


def save(name, mode, left, right, **options):
    picture = Image.new(mode, (17, 9), left)
    picture.paste(right, (8, 0, 17, 9))
    picture.save(os.path.join(HERE, name + ".jpg"), quality=95, optimize=True, **options)


RED, BLUE = (200, 30, 20), (20, 40, 210)
save("color", "RGB", RED, BLUE, subsampling="4:4:4")
save("restarts", "RGB", RED, BLUE, subsampling="4:2:0", restart_marker_blocks=1)
save("progressive", "RGB", RED, BLUE, subsampling="4:4:4", progressive=True)
save("gray", "L", 30, 220)
save("gray-progressive", "L", 30, 220, progressive=True)
save("print", "CMYK", (0, 255, 255, 51), (255, 255, 0, 51))
