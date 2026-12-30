# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Build the textured character used by the model reduction tests.

Replaces player.blend and player.glb in the output folder.

    blender --background --python player.py -- <folder>

Or with standalone Python:

    pip install bpy==5.3.1
    python player.py <folder>
"""

import math
import os
import struct
import sys
import zlib

import bpy  # Before the other modules of Blender, which come with it.
import bmesh
import numpy as np
from mathutils import Euler, Matrix, Vector

FOLDER = os.path.abspath(sys.argv[-1])
FPS = 30
FRONT = Vector((0, -1, 0))
SIDES = {"L": 1, "R": -1}

HIP = Vector((0.095, 0, 0.90))
ANKLE = Vector((0.095, 0, 0.09))
SHOULDER = Vector((0.185, 0.005, 1.42))
ARM = Vector((1, 0, -1)).normalized()
UPPER_ARM, FOREARM = 0.29, 0.26

# ---------------------------------------------------------------- Picture

# Industrial jumpsuit palette.
SUIT = (198, 132, 48)
SUIT_DARK = (176, 114, 40)
GEAR = (46, 51, 58)
GEAR_LIGHT = (68, 75, 84)
SOLE = (30, 34, 39)
TRIM = (218, 220, 214)
METAL = (152, 158, 164)
VISOR_DARK = (24, 34, 42)
VISOR_MID = (38, 54, 66)
VISOR_SHINE = (112, 146, 160)

# Where each part is in the 512x512 picture, in pixels: left, top, right, bottom.
# Ochre suit parts occupy the left and right columns; dark gear parts share the
# middle column so mipmaps never bleed ochre onto dark gloves, boots, or belt.
PARTS = {
    "head": (0, 0, 256, 224),
    "torso": (0, 224, 256, 512),
    "visor": (256, 0, 384, 96),
    "pack": (256, 96, 384, 176),
    "belt": (256, 176, 384, 240),
    "hand": (256, 240, 384, 320),
    "boot": (256, 320, 384, 416),
    "foot": (256, 416, 384, 512),
    "arm": (384, 0, 512, 224),
    "leg": (384, 224, 512, 512),
}


def write_png(path, rgb):
    """Writes an HxWx3 uint8 array as an RGB PNG without external libraries."""
    height, width, _ = rgb.shape
    raw = np.hstack([np.zeros((height, 1), dtype=np.uint8), rgb.reshape(height, width * 3)])

    def chunk(kind, data):
        crc = zlib.crc32(kind + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", crc)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    with open(path, "wb") as out:
        out.write(b"\x89PNG\r\n\x1a\n")
        out.write(chunk(b"IHDR", header))
        out.write(chunk(b"IDAT", zlib.compress(raw.tobytes(), level=9)))
        out.write(chunk(b"IEND", b""))


def paint(path):
    size = 512
    img = np.zeros((size, size, 3), dtype=np.float32)
    img[:, :] = GEAR

    def region(part, area=(0, 0, 1, 1)):
        left, top, right, bottom = PARTS[part]
        w, h = right - left, bottom - top
        a, b, c, d = area
        x0 = max(left, int(round(left + a * w)))
        x1 = min(right, int(round(left + c * w)))
        y0 = max(top, int(round(top + b * h)))
        y1 = min(bottom, int(round(top + d * h)))
        return slice(y0, y1), slice(x0, x1)

    def box(part, area, color):
        ys, xs = region(part, area)
        img[ys, xs] = color

    def vgrad(part, area, top_color, bottom_color):
        ys, xs = region(part, area)
        h = max(ys.stop - ys.start, 1)
        t = np.linspace(0.0, 1.0, h, dtype=np.float32)[:, None, None]
        a = np.array(top_color, dtype=np.float32)
        b = np.array(bottom_color, dtype=np.float32)
        img[ys, xs] = a * (1.0 - t) + b * t

    def shade_v(part, area, top_mul, bottom_mul):
        ys, xs = region(part, area)
        h = max(ys.stop - ys.start, 1)
        t = np.linspace(top_mul, bottom_mul, h, dtype=np.float32)[:, None, None]
        img[ys, xs] *= t

    def scale(color, factor):
        return tuple(max(0.0, min(255.0, c * factor)) for c in color)

    whole = (0, 0, 1, 1)

    # Helmet hood & dark neck seal ring (u=0.5 is front, u=0/1 is back).
    vgrad("head", whole, scale(SUIT, 1.06), scale(SUIT, 0.92))
    # Subtle center seam along back of hood.
    box("head", (0.0, 0.0, 0.018, 0.72), scale(SUIT, 0.86))
    box("head", (0.982, 0.0, 1.0, 0.72), scale(SUIT, 0.86))
    # Clean reflective trim stripe along the back crown of the helmet.
    box("head", (0.0, 0.16, 0.14, 0.205), TRIM)
    box("head", (0.86, 0.16, 1.0, 0.205), TRIM)
    # Thick ribbed dark charcoal neck seal collar at bottom.
    box("head", (0.0, 0.68, 1.0, 0.72), scale(GEAR, 0.78))
    vgrad("head", (0.0, 0.72, 1.0, 1.0), GEAR_LIGHT, scale(GEAR, 0.76))
    box("head", (0.0, 0.81, 1.0, 0.845), scale(GEAR, 0.66))
    box("head", (0.0, 0.895, 1.0, 0.93), scale(GEAR, 0.66))

    # Panoramic curved visor shield (beveled dark frame + tinted glass + soft sheen).
    box("visor", whole, scale(GEAR, 0.78))
    box("visor", (0.05, 0.07, 0.95, 0.93), GEAR_LIGHT)
    vgrad("visor", (0.09, 0.12, 0.91, 0.88), VISOR_MID, VISOR_DARK)
    # Diagonal specular highlight band across the visor glass.
    ys, xs = region("visor", (0.10, 0.13, 0.90, 0.87))
    vh, vw = ys.stop - ys.start, xs.stop - xs.start
    yy, xx = np.mgrid[0:vh, 0:vw]
    u = xx / max(vw - 1, 1)
    v = yy / max(vh - 1, 1)
    diag = (u * 0.85 + v * 0.55) - 0.50
    sheen = np.exp(-((diag / 0.11) ** 2)) * np.clip(1.0 - v * 0.85, 0.0, 1.0)
    thin = np.exp(-(((diag - 0.19) / 0.035) ** 2)) * np.clip(1.0 - v * 0.7, 0.0, 1.0)
    glow = np.clip(sheen * 0.65 + thin * 0.38, 0.0, 1.0)[:, :, None]
    shine_col = np.array(VISOR_SHINE, dtype=np.float32)
    img[ys, xs] = img[ys, xs] * (1.0 - glow) + shine_col * glow

    # Compact back rebreather pack & helmet side pods.
    # Note: loft u=0/1 faces outward (+Y back), u=0.5 faces into the torso.
    vgrad("pack", whole, GEAR_LIGHT, scale(GEAR, 0.78))
    # Clean reflective top stripe and horizontal vent grooves centered on back face (u=0/1).
    for a, b in ((0.0, 0.18), (0.82, 1.0)):
        box("pack", (a, 0.22, b, 0.28), TRIM)
        box("pack", (a, 0.38, b, 0.43), scale(GEAR, 0.60))
        box("pack", (a, 0.49, b, 0.54), scale(GEAR, 0.60))
        box("pack", (a, 0.60, b, 0.65), scale(GEAR, 0.60))
    # Subtle warm amber status bar near bottom of pack back face.
    box("pack", (0.0, 0.74, 0.10, 0.80), SUIT)
    box("pack", (0.90, 0.74, 1.0, 0.80), SUIT)

    # Jumpsuit with a dark shoulder yoke and a single chest stripe.
    vgrad("torso", whole, scale(SUIT, 1.04), scale(SUIT_DARK, 0.94))
    # Clean dark charcoal shoulder yoke flowing from neck collar to sleeve caps.
    vgrad("torso", (0.0, 0.0, 1.0, 0.15), GEAR_LIGHT, GEAR)
    box("torso", (0.0, 0.15, 1.0, 0.17), scale(GEAR, 0.74))
    # Single crisp horizontal chest/back band with pale reflective stripe.
    box("torso", (0.0, 0.29, 1.0, 0.365), GEAR)
    box("torso", (0.0, 0.312, 1.0, 0.342), TRIM)
    # Subtle center front zip seam (clean, minimal).
    box("torso", (0.494, 0.17, 0.506, 0.62), scale(SUIT_DARK, 0.72))
    # Subtle side seams for tailored silhouette.
    box("torso", (0.245, 0.17, 0.255, 0.60), scale(SUIT_DARK, 0.84))
    box("torso", (0.745, 0.17, 0.755, 0.60), scale(SUIT_DARK, 0.84))
    # Dark shadow zone under 3D belt.
    box("torso", (0.0, 0.61, 1.0, 0.71), scale(GEAR, 0.82))
    # Subtle AO under belt and at lower pelvis.
    shade_v("torso", (0.0, 0.71, 1.0, 0.79), 0.82, 1.0)
    shade_v("torso", (0.0, 0.86, 1.0, 1.0), 1.0, 0.76)

    # 3D waist belt strap + clean matte-steel front buckle.
    vgrad("belt", whole, GEAR_LIGHT, scale(GEAR, 0.74))
    box("belt", (0.0, 0.16, 1.0, 0.24), scale(GEAR, 0.65))
    box("belt", (0.0, 0.76, 1.0, 0.84), scale(GEAR, 0.65))
    # Side pouches / belt keepers.
    for cx in (0.28, 0.72):
        box("belt", (cx - 0.045, 0.12, cx + 0.045, 0.88), scale(GEAR, 0.82))
    # Front buckle.
    box("belt", (0.455, 0.10, 0.545, 0.90), scale(GEAR, 0.55))
    vgrad("belt", (0.465, 0.18, 0.535, 0.82), scale(METAL, 1.08), scale(METAL, 0.82))
    box("belt", (0.494, 0.22, 0.506, 0.78), scale(GEAR, 0.70))

    # Sleeves: ochre jumpsuit + charcoal shoulder reinforcement + trim band + wrist cuff.
    vgrad("arm", whole, scale(SUIT, 1.04), scale(SUIT_DARK, 0.94))
    vgrad("arm", (0.0, 0.0, 1.0, 0.11), GEAR_LIGHT, GEAR)
    box("arm", (0.0, 0.26, 1.0, 0.34), GEAR)
    box("arm", (0.0, 0.285, 1.0, 0.315), TRIM)
    # Subtle elbow pad patch on back/outer arm.
    box("arm", (0.0, 0.48, 0.22, 0.62), GEAR)
    box("arm", (0.78, 0.48, 1.0, 0.62), GEAR)
    # Heavy charcoal wrist seal cuff.
    vgrad("arm", (0.0, 0.84, 1.0, 1.0), GEAR_LIGHT, scale(GEAR, 0.75))
    box("arm", (0.0, 0.88, 1.0, 0.92), scale(GEAR, 0.65))

    # Legs: slightly grounded ochre trousers + reinforced charcoal knee pads + cuff.
    vgrad("leg", whole, scale(SUIT, 0.98), scale(SUIT_DARK, 0.90))
    # Subtle thigh side seam.
    box("leg", (0.24, 0.0, 0.26, 0.90), scale(SUIT_DARK, 0.82))
    box("leg", (0.74, 0.0, 0.76, 0.90), scale(SUIT_DARK, 0.82))
    # Clean dark charcoal knee pads on the front (u=0.5).
    box("leg", (0.30, 0.43, 0.70, 0.63), scale(GEAR, 0.72))
    vgrad("leg", (0.32, 0.45, 0.68, 0.61), GEAR_LIGHT, GEAR)
    box("leg", (0.34, 0.52, 0.66, 0.545), scale(GEAR, 0.68))
    # Boot-top shadow.
    shade_v("leg", (0.0, 0.82, 1.0, 1.0), 1.0, 0.76)

    # Heavy protective boots (shaft + foot with darker sole).
    vgrad("boot", whole, GEAR_LIGHT, scale(GEAR, 0.76))
    box("boot", (0.0, 0.0, 1.0, 0.14), scale(GEAR_LIGHT, 1.08))
    box("boot", (0.0, 0.14, 1.0, 0.19), scale(GEAR, 0.62))
    box("boot", (0.0, 0.72, 1.0, 0.78), scale(GEAR, 0.68))

    vgrad("foot", whole, scale(GEAR_LIGHT, 0.94), scale(GEAR, 0.80))
    # Darker rugged sole along bottom edges (outline starts & ends at z=0).
    box("foot", (0.0, 0.0, 0.16, 1.0), SOLE)
    box("foot", (0.84, 0.0, 1.0, 1.0), SOLE)
    # Subtle reinforced toe cap at front (v=0.72..1.0).
    box("foot", (0.16, 0.72, 0.84, 1.0), scale(GEAR, 0.88))

    # Heavy charcoal work gloves.
    vgrad("hand", whole, GEAR_LIGHT, scale(GEAR, 0.78))
    box("hand", (0.0, 0.0, 1.0, 0.16), scale(GEAR, 0.72))
    box("hand", (0.25, 0.35, 0.75, 0.52), scale(GEAR_LIGHT, 1.06))

    # Subtle deterministic matte fabric grain so surfaces don't look plastic.
    rng = np.random.default_rng(7)
    noise = rng.uniform(0.97, 1.03, (size // 2, size // 2, 1)).astype(np.float32)
    noise = np.repeat(np.repeat(noise, 2, axis=0), 2, axis=1)
    # Keep visor glass smooth without cloth grain.
    vy, vx = region("visor", (0.06, 0.08, 0.94, 0.92))
    noise[vy, vx] = 1.0
    img = np.clip(np.rint(img * noise), 0, 255).astype(np.uint8)
    write_png(path, img)


# ---------------------------------------------------------------- Shape


class Shape:
    def __init__(self):
        self.points, self.weights = [], []
        self.faces, self.places = [], []

    def point(self, at, weights):
        self.points.append(Vector(at))
        self.weights.append(weights)
        return len(self.points) - 1

    def uv_at(self, part, u, v):
        left, top, right, bottom = PARTS[part]
        pad = 4
        x = left + pad + u * (right - left - 2 * pad)
        y = top + pad + v * (bottom - top - 2 * pad)
        return (x / 512, 1 - y / 512)

    def loft(self, part, rings, weights, closed=(True, True)):
        """A skin over rings of points, which all have as many. The first point
        of a ring is at the left edge of the part's picture, the first ring at
        its top."""
        length = [0.0]
        for a, b in zip(rings, rings[1:]):
            middle = [sum(ring, Vector()) / len(ring) for ring in (a, b)]
            length.append(length[-1] + (middle[1] - middle[0]).length)
        total = max(length[-1], 1e-6)

        sides = len(rings[0])
        ids = [[self.point(at, weights(at)) for at in ring] for ring in rings]
        for i in range(len(rings) - 1):
            v, w = length[i] / total, length[i + 1] / total
            for k in range(sides):
                n = (k + 1) % sides
                self.faces.append((ids[i][k], ids[i][n], ids[i + 1][n], ids[i + 1][k]))
                a, b = k / sides, (k + 1) / sides
                self.places.append(
                    [
                        self.uv_at(part, a, v),
                        self.uv_at(part, b, v),
                        self.uv_at(part, b, w),
                        self.uv_at(part, a, w),
                    ]
                )
        for close, ring, v in ((closed[0], 0, 0.0), (closed[1], -1, 1.0)):
            if close:
                self.faces.append(tuple(ids[ring]))
                self.places.append([self.uv_at(part, (k + 0.5) / sides, v) for k in range(sides)])

    def grid(self, part, rows, weights):
        """An open rectangular patch of points (rows x cols) mapped 0..1 on part."""
        nrows, ncols = len(rows), len(rows[0])
        ids = [[self.point(at, weights(at)) for at in row] for row in rows]
        for r in range(nrows - 1):
            v0, v1 = r / (nrows - 1), (r + 1) / (nrows - 1)
            for c in range(ncols - 1):
                u0, u1 = c / (ncols - 1), (c + 1) / (ncols - 1)
                self.faces.append((ids[r][c], ids[r][c + 1], ids[r + 1][c + 1], ids[r + 1][c]))
                self.places.append(
                    [
                        self.uv_at(part, u0, v0),
                        self.uv_at(part, u1, v0),
                        self.uv_at(part, u1, v1),
                        self.uv_at(part, u0, v1),
                    ]
                )


def oval(middle, along, wide, deep, sides):
    """A ring around the direction `along`, which starts at the back."""
    side = FRONT.cross(along).normalized()
    ring = []
    for k in range(sides):
        turn = math.tau * k / sides - math.pi
        ring.append(
            Vector(middle) + FRONT * deep * math.cos(turn) + side * wide * math.sin(turn)
        )
    return ring


def squircle(middle, along, wide, deep, sides, power=0.82):
    """A softly squared oval ring for structured gear like packs and helmets."""
    side = FRONT.cross(along).normalized()
    ring = []
    for k in range(sides):
        turn = math.tau * k / sides - math.pi
        c, s = math.cos(turn), math.sin(turn)
        c = math.copysign(abs(c) ** power, c)
        s = math.copysign(abs(s) ** power, s)
        ring.append(Vector(middle) + FRONT * deep * c + side * wide * s)
    return ring


def split(value, joints, blend=0.08):
    """Weights along a chain of bones: the first bone, then pairs of where the
    next bone begins and that bone. They mix within `blend` metres around each joint."""
    weights = {joints[0]: 1.0}
    for at, bone in joints[1:]:
        share = min(max((value - at) / blend + 0.5, 0), 1)
        weights = {name: w * (1 - share) for name, w in weights.items()}
        weights[bone] = share
    return {name: w for name, w in weights.items() if w > 0}


def build():
    shape = Shape()
    up = Vector((0, 0, 1))

    # --- Torso jumpsuit (broader shoulders, cleaner taper, smooth hip blend) ---
    # Height, half-width, half-depth, forward offset.
    torso = [
        (1.505, 0.074, 0.074, 0.0),
        (1.475, 0.142, 0.094, 0.0),
        (1.425, 0.204, 0.112, 0.002),
        (1.340, 0.198, 0.128, 0.008),
        (1.225, 0.180, 0.120, 0.006),
        (1.080, 0.158, 0.106, 0.000),
        (0.985, 0.170, 0.114, -0.002),
        (0.900, 0.182, 0.118, -0.005),
        (0.830, 0.136, 0.104, -0.004),
        (0.790, 0.056, 0.064, 0.0),
    ]
    torso_chain = ["pelvis", (1.03, "spine"), (1.2, "chest")]
    shape.loft(
        "torso",
        [oval((0, -f, z), up, w, d, 14) for z, w, d, f in torso],
        lambda at: split(at.z, torso_chain),
    )

    # --- 3D Waist Utility Belt (rigid on pelvis so crouch never shears hitboxes) ---
    belt = [
        (1.038, 0.158, 0.106, 0.000),
        (1.030, 0.171, 0.119, 0.002),
        (0.980, 0.176, 0.122, 0.000),
        (0.970, 0.165, 0.112, -0.002),
    ]
    shape.loft(
        "belt",
        [squircle((0, -f, z), up, w, d, 14, power=0.88) for z, w, d, f in belt],
        lambda at: {"pelvis": 1.0},
    )

    # --- Slim Compact Back Filter / Rebreather Pack (stays below crouch ceiling) ---
    pack = [
        (1.425, 0.075, 0.022, 0.100),
        (1.405, 0.102, 0.036, 0.112),
        (1.235, 0.104, 0.038, 0.115),
        (1.205, 0.082, 0.024, 0.102),
    ]
    shape.loft(
        "pack",
        [squircle((0, y, z), up, w, d, 10, power=0.65) for z, w, d, y in pack],
        lambda at: {"chest": 1.0},
    )

    # --- Smooth Rounded Helmet & Ribbed Neck Seal ---
    helmet = [
        (1.798, 0.032, 0.042, -0.006),
        (1.785, 0.064, 0.082, -0.006),
        (1.750, 0.086, 0.108, -0.002),
        (1.700, 0.092, 0.114, 0.002),
        (1.640, 0.088, 0.110, 0.006),
        (1.590, 0.078, 0.098, 0.012),
        (1.558, 0.064, 0.074, 0.004),
        (1.535, 0.066, 0.070, 0.000),
        (1.500, 0.068, 0.070, 0.000),
        (1.468, 0.066, 0.068, 0.000),
        (1.456, 0.058, 0.062, 0.000),
    ]
    shape.loft(
        "head",
        [oval((0, -f, z), up, w, d, 16) for z, w, d, f in helmet],
        lambda at: split(at.z, ["neck", (1.55, "head")], blend=0.03),
    )

    # --- 3D Curved Panoramic Visor Shield (instant front readability, zero face) ---
    # Each band: (z, width_scale, depth_push, half_angle_deg)
    visor_bands = [
        (1.738, 0.80, 0.000, 48),
        (1.724, 0.96, 0.013, 58),
        (1.668, 1.02, 0.016, 62),
        (1.612, 0.94, 0.013, 54),
        (1.594, 0.78, 0.000, 44),
    ]
    cols = 9
    visor_rows = []
    for z, wscale, push, deg in visor_bands:
        # Interpolate helmet radius at height z.
        t = (z - 1.590) / (1.750 - 1.590)
        rx = 0.078 + (0.092 - 0.078) * math.sin(min(max(t, 0.0), 1.0) * math.pi * 0.75)
        ry = 0.098 + (0.114 - 0.098) * math.sin(min(max(t, 0.0), 1.0) * math.pi * 0.75)
        row = []
        for c in range(cols):
            u = c / (cols - 1)
            ang = math.radians(-deg + 2 * deg * u)
            # Tuck extreme left/right edge columns flush into helmet shell.
            edge = 0.0 if c in (0, cols - 1) else push
            # Subtle upward arch in the middle of the visor top/bottom.
            arch = 0.008 * math.cos(ang) * (1.0 if z > 1.66 else -0.6)
            x = (rx * wscale + edge) * math.sin(ang)
            y = -(ry + edge) * math.cos(ang) - 0.004
            row.append(Vector((x, y, z + arch)))
        visor_rows.append(row)
    shape.grid("visor", visor_rows, lambda at: {"head": 1.0})

    # --- Subtle Helmet Side Ear-Seal Pods ---
    for side in SIDES.values():
        pod_rings = []
        for offset, radius in ((0.076, 0.032), (0.090, 0.030), (0.099, 0.022)):
            ring = []
            for k in range(10):
                ang = math.tau * k / 10
                y = 0.004 + radius * math.cos(ang)
                z = 1.655 + radius * math.sin(ang)
                ring.append(Vector((side * offset, y, z)))
            pod_rings.append(ring)
        shape.loft("pack", pod_rings, lambda at: {"head": 1.0})

    # --- Symmetrical Limbs (Sleeves, Wrist Cuffs, Heavy Gloves, Trousers, Boots) ---
    for name, side in SIDES.items():
        mirror = Matrix.Diagonal((side, 1, 1))

        def ring(points):
            return [mirror @ at for at in points]

        # Trousers (fuller cut, 12-sided).
        leg = [
            (0.890, 0.076, 0.090, 0.0),
            (0.800, 0.090, 0.104, 0.0),
            (0.660, 0.082, 0.094, 0.004),
            (0.530, 0.068, 0.076, 0.008),
            (0.480, 0.066, 0.075, 0.012),
            (0.430, 0.064, 0.072, 0.004),
            (0.330, 0.066, 0.076, -0.008),
            (0.220, 0.058, 0.064, -0.004),
        ]
        leg_chain = [f"shin.{name}", (0.48, f"thigh.{name}")]
        shape.loft(
            "leg",
            [ring(oval((HIP.x, -f, z), up, w, d, 12)) for z, w, d, f in leg],
            lambda at, chain=leg_chain: split(at.z, chain),
        )

        # Chunky protective boot shaft with collar rim.
        boot = [
            (0.275, 0.056, 0.062, 0.0),
            (0.265, 0.068, 0.074, 0.0),
            (0.235, 0.066, 0.072, 0.0),
            (0.150, 0.058, 0.064, 0.0),
            (0.050, 0.048, 0.060, 0.0),
        ]
        boot_chain = [f"foot.{name}", (0.11, f"shin.{name}")]
        shape.loft(
            "boot",
            [ring(oval((HIP.x, -f, z), up, w, d, 12)) for z, w, d, f in boot],
            lambda at, chain=boot_chain: split(at.z, chain),
        )

        # Sturdy industrial boot foot (flat sole at z=0 for exact foot contact).
        # Forward position, half-width, height.
        foot = [
            (-0.080, 0.034, 0.060),
            (-0.062, 0.046, 0.090),
            (0.030, 0.050, 0.105),
            (0.106, 0.056, 0.072),
            (0.166, 0.050, 0.056),
            (0.195, 0.032, 0.036),
        ]
        outline = [
            (-1.0, 0.0),
            (-1.0, 0.40),
            (-0.75, 0.90),
            (-0.35, 1.0),
            (0.35, 1.0),
            (0.75, 0.90),
            (1.0, 0.40),
            (1.0, 0.0),
        ]
        foot_chain = [f"foot.{name}", (0.11, f"toe.{name}")]
        shape.loft(
            "foot",
            [
                ring([Vector((HIP.x + x * w, -y, z * h)) for x, z in outline])
                for y, w, h in foot
            ],
            lambda at, chain=foot_chain: split(-at.y, chain),
        )

        def along(rings, sides):
            return [ring(oval(SHOULDER + ARM * t, -ARM, w, d, sides)) for t, w, d in rings]

        def on_arm(at, joints):
            return split((mirror @ at - SHOULDER).dot(ARM), joints)

        # Sleeves (smooth deltoid integration + raised wrist seal cuff).
        sleeve = [
            (-0.055, 0.042, 0.052),
            (-0.010, 0.060, 0.072),
            (0.065, 0.068, 0.076),
            (0.175, 0.060, 0.066),
            (0.250, 0.055, 0.060),
            (0.290, 0.054, 0.059),
            (0.335, 0.054, 0.058),
            (0.435, 0.048, 0.052),
            (0.495, 0.043, 0.047),
            (0.508, 0.050, 0.054),
            (0.542, 0.048, 0.052),
            (0.550, 0.038, 0.042),
        ]
        arm_joints = [f"shoulder.{name}", (0.0, f"upper_arm.{name}"), (0.29, f"forearm.{name}")]
        shape.loft(
            "arm", along(sleeve, 12), lambda at, joints=arm_joints: on_arm(at, joints)
        )

        # Heavy rounded work gloves (no skinny flat hands).
        glove = [
            (0.530, 0.034, 0.038),
            (0.565, 0.034, 0.042),
            (0.615, 0.031, 0.048),
            (0.665, 0.027, 0.046),
            (0.708, 0.021, 0.040),
            (0.732, 0.012, 0.024),
        ]
        glove_joints = [f"forearm.{name}", (0.55, f"hand.{name}")]
        shape.loft(
            "hand", along(glove, 10), lambda at, joints=glove_joints: on_arm(at, joints)
        )
        thumb = [
            (0.575, 0.032, 0.016),
            (0.620, 0.054, 0.015),
            (0.662, 0.064, 0.010),
        ]
        thumb_rings = []
        for t, forward, radius in thumb:
            middle = SHOULDER + ARM * t + FRONT * forward
            thumb_rings.append(ring(oval(middle, -ARM, radius, radius, 6)))
        shape.loft("hand", thumb_rings, lambda at, name=name: {f"hand.{name}": 1.0})
    return shape


def add(name, data):
    thing = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(thing)
    return thing


def make_mesh(rig, picture):
    shape = build()
    mesh = bpy.data.meshes.new("Player")
    mesh.from_pydata(shape.points, [], shape.faces)
    layer = mesh.uv_layers.new(name="UVMap")
    for polygon, places in zip(mesh.polygons, shape.places):
        for loop, place in zip(polygon.loop_indices, places):
            layer.data[loop].uv = place
    edit = bmesh.new()
    edit.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(edit, faces=edit.faces)
    bmesh.ops.triangulate(edit, faces=edit.faces)
    edit.to_mesh(mesh)
    edit.free()
    mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
    mesh.set_sharp_from_angle(angle=math.radians(52))

    material = bpy.data.materials.new("player")
    material.use_nodes = True
    nodes = material.node_tree.nodes
    surface = nodes["Principled BSDF"]
    surface.inputs["Roughness"].default_value = 1
    image = nodes.new("ShaderNodeTexImage")
    image.image = bpy.data.images.load(picture)
    image.image.name = "player"
    image.image.pack()
    image.image.filepath = ""
    material.node_tree.links.new(image.outputs["Color"], surface.inputs["Base Color"])
    mesh.materials.append(material)

    body = add("Player", mesh)
    body.parent = rig
    for i, weights in enumerate(shape.weights):
        for bone, weight in weights.items():
            group = body.vertex_groups.get(bone) or body.vertex_groups.new(name=bone)
            group.add([i], weight, "REPLACE")
    body.modifiers.new("Armature", "ARMATURE").object = rig
    return body


# ---------------------------------------------------------------- Skeleton


def make_rig():
    armature = bpy.data.armatures.new("Skeleton")
    rig = add("Skeleton", armature)
    rig.show_in_front = True
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")

    def bone(name, head, tail, parent=None, deform=True, x_axis=(1, 0, 0)):
        new = armature.edit_bones.new(name)
        new.head, new.tail, new.use_deform = head, tail, deform
        # Every bone bends around its X axis.
        new.align_roll(Vector(x_axis).cross(new.tail - new.head))
        if parent:
            new.parent = armature.edit_bones[parent]

    bone("root", (0, 0, 0), (0, 0, 0.1))
    spine = [("pelvis", 0.95), ("spine", 1.03), ("chest", 1.2), ("neck", 1.47), ("head", 1.56)]
    parent = "root"
    for (name, low), high in zip(spine, [z for _, z in spine[1:]] + [1.8]):
        bone(name, (0, 0, low), (0, 0, high), parent)
        parent = name
    for name, side in SIDES.items():
        mirror = Matrix.Diagonal((side, 1, 1))
        arm = [SHOULDER + ARM * t for t in (0, UPPER_ARM, UPPER_ARM + FOREARM, 0.73)]
        bend = mirror @ ARM.cross(FRONT) * -side
        bone(f"shoulder.{name}", mirror @ Vector((0.03, 0, 1.43)), mirror @ arm[0], "chest")
        parent = f"shoulder.{name}"
        for part, a, b in zip(("upper_arm", "forearm", "hand"), arm, arm[1:]):
            bone(f"{part}.{name}", mirror @ a, mirror @ b, parent, x_axis=bend)
            parent = f"{part}.{name}"
        leg = [HIP, (HIP.x, -0.01, 0.48), ANKLE, (HIP.x, -0.11, 0.02), (HIP.x, -0.19, 0.02)]
        leg = [mirror @ Vector(at) for at in leg]
        parent = "pelvis"
        for part, a, b in zip(("thigh", "shin", "foot", "toe"), leg, leg[1:]):
            bone(f"{part}.{name}", a, b, parent)
            parent = f"{part}.{name}"
        # Move these to pose a leg. They are left out of player.glb.
        bone(f"foot_control.{name}", leg[2], leg[3], deform=False)
        knee = leg[1] + FRONT * 0.5
        bone(f"knee_control.{name}", knee, knee + FRONT * 0.08, deform=False)

    bpy.ops.object.mode_set(mode="POSE")
    for name in SIDES:
        bend = rig.pose.bones[f"shin.{name}"].constraints.new("IK")
        bend.target, bend.subtarget = rig, f"foot_control.{name}"
        bend.pole_target, bend.pole_subtarget = rig, f"knee_control.{name}"
        bend.chain_count, bend.iterations = 2, 200
        bend.pole_angle = straight_pole(rig, bend, f"shin.{name}")
        turn = rig.pose.bones[f"foot.{name}"].constraints.new("COPY_ROTATION")
        turn.target, turn.subtarget = rig, f"foot_control.{name}"
    for posed in rig.pose.bones:
        posed.rotation_mode = "QUATERNION"
    bpy.ops.object.mode_set(mode="OBJECT")
    return rig


def straight_pole(rig, constraint, bone):
    """The angle at which the control leaves the resting leg as it is."""

    def away(angle):
        constraint.pole_angle = angle
        bpy.context.view_layer.update()
        rest = rig.data.bones[bone].matrix_local.to_3x3()
        return (rig.pose.bones[bone].matrix.to_3x3() @ rest.inverted()).to_quaternion().angle

    return min((math.radians(a) for a in (-90, 0, 90, 180)), key=away)


# ---------------------------------------------------------------- Poses

# A pose is a dictionary of lists of numbers, so that poses can be mixed:
#   pelvis        how far it is moved, and turned in degrees
#   spine ... toe.R   how far they are turned from their parent, in degrees
#   arm.L         from the shoulder to the wrist, as if the chest was upright.
#                 X points away from the body on both sides.
#   elbow.L       the direction in which the elbow points, in the same way
#   knees         how far they point outwards, compared with forwards
#   foot.L        ankle: away from the middle, Y, Z; and turned in degrees
# Turning around X by a positive angle leans forward and points toes down.

STAND = {
    "knees": [0.18],
    "pelvis": [0, 0, -0.012, 0, 0, 0],
    "spine": [1, 0, 0],
    "chest": [2, 0, 0],
    "neck": [4, 0, 0],
    "head": [-6, 0, 0],
}
for _side in SIDES:
    STAND |= {
        f"arm.{_side}": [0.075, -0.06, -0.525],
        f"elbow.{_side}": [0.5, 1, 0],
        f"hand.{_side}": [0, 0, 0],
        f"foot.{_side}": [0.115, 0, 0.09, 0, 0, 10],
        f"toe.{_side}": [0, 0, 0],
    }


def mix(a, b, share):
    return {k: [x + (y - x) * share for x, y in zip(a[k], b[k])] for k in a}


def ease(x):
    return x * x * (3 - 2 * x)


def wave(phase, late=0.0):
    return math.sin(math.tau * (phase - late))


def curve(keys, at):
    """A smooth curve through pairs of time and numbers."""
    i = max(k for k in range(len(keys) - 1) if keys[k][0] <= at)
    (t0, a), (t1, b) = keys[i], keys[i + 1]

    def slope(k, n):
        low, high = max(k - 1, 0), min(k + 1, len(keys) - 1)
        return (keys[high][1][n] - keys[low][1][n]) / (keys[high][0] - keys[low][0])

    x, span = (at - t0) / (t1 - t0), t1 - t0
    return [
        (2 * x**3 - 3 * x**2 + 1) * p
        + (x**3 - 2 * x**2 + x) * span * slope(i, n)
        + (3 * x**2 - 2 * x**3) * q
        + (x**3 - x**2) * span * slope(i + 1, n)
        for n, (p, q) in enumerate(zip(a, b))
    ]


def on_ground(x, y, pitch, yaw=6):
    """A foot that stands on its toes or its heel, and those toes. `y` is where
    the ankle would be if it was flat."""
    pivot = Vector((0, -0.11, -0.07)) if pitch > 0 else Vector((0, 0.07, -0.09))
    ankle = pivot - Matrix.Rotation(math.radians(pitch), 3, "X") @ pivot
    at = [x, y + ankle.y, ANKLE.z + ankle.z]
    return at + [pitch, 0, yaw], [-max(pitch, 0), 0, 0]


def stand(**changes):
    return STAND | {k.replace("_L", ".L").replace("_R", ".R"): v for k, v in changes.items()}


def idle(t):
    breath = wave(t)
    pose = stand(
        pelvis=[0.006 * wave(t, 0.1), 0, -0.014 + 0.002 * breath, 0, 0, 0],
        spine=[1.5 - 0.6 * breath, 0, 0],
        chest=[2.5 - 1.6 * breath, 0, 0],
        neck=[4 + 0.6 * breath, 0, 0],
        head=[-7 + 1.4 * breath, 0, 1.5 * wave(t, 0.3)],
        foot_L=[0.12, -0.05, 0.09, 0, 0, 12],
        foot_R=[0.12, 0.05, 0.09, 0, 0, 16],
    )
    for side in SIDES:
        pose[f"arm.{side}"] = [0.08, -0.07, -0.52 + 0.006 * breath]
    return pose


def walk(t):
    pose = stand(
        pelvis=[0.018 * wave(t, 0.05), 0, -0.036 - 0.018 * math.cos(2 * math.tau * t), 2, 0, 0],
        spine=[2, 0, 0],
        chest=[2, 0, 7 * math.cos(math.tau * t)],
        neck=[2, 0, -3 * math.cos(math.tau * t)],
        head=[-6, 0, -3 * math.cos(math.tau * t)],
    )
    pose["pelvis"][5] = -5 * math.cos(math.tau * t)
    for side, phase in (("L", t % 1), ("R", (t + 0.5) % 1)):
        if phase < WALK_DUTY:
            s = phase / WALK_DUTY
            pitch = curve([(0, [-18]), (0.18, [0]), (0.55, [0]), (1, [38])], s)[0]
            if 0.18 <= s <= 0.55:
                pitch = 0
            foot, toe = on_ground(0.085, -0.33 + 0.72 * s, pitch)
        else:
            s = (phase - WALK_DUTY) / (1 - WALK_DUTY)
            start, end = on_ground(0.085, 0.39, 38), on_ground(0.085, -0.33, -18)
            foot = [a + (b - a) * ease(s) for a, b in zip(start[0], end[0])]
            foot[2] += 0.05 * math.sin(math.pi * s)
            toe = [a * (1 - ease(min(s * 2, 1))) for a in start[1]]
        pose[f"foot.{side}"], pose[f"toe.{side}"] = foot, toe
        # An arm swings against the leg on its side.
        swing = -math.cos(math.tau * phase)
        pose[f"arm.{side}"] = [0.07, -0.08 - 0.2 * swing, -0.49 + 0.03 * swing]
    return pose


def run(t):
    pose = stand(
        pelvis=[0, 0, -0.055 + 0.03 * math.cos(2 * math.tau * (t - 0.33)), 10, 0, 0],
        spine=[5, 0, 0],
        chest=[5, 0, 16 * math.cos(math.tau * (t - 0.05))],
        neck=[-4, 0, -7 * math.cos(math.tau * (t - 0.05))],
        head=[-12, 0, -4 * math.cos(math.tau * (t - 0.05))],
    )
    pose["pelvis"][5] = -8 * math.cos(math.tau * (t - 0.05))
    for side, phase in (("L", t % 1), ("R", (t + 0.5) % 1)):
        if phase < RUN_DUTY:
            s = phase / RUN_DUTY
            foot, toe = on_ground(0.07, -0.33 + 0.813 * s, 4 + 51 * s * s, 3)
        else:
            s = (phase - RUN_DUTY) / (1 - RUN_DUTY)
            start, end = on_ground(0.07, 0.483, 55, 3), on_ground(0.07, -0.33, 4, 3)
            way = [
                (0, start[0]),
                (0.28, [0.075, 0.46, 0.50, 95, 0, 3]),
                (0.55, [0.08, 0.02, 0.44, 55, 0, 3]),
                (0.8, [0.08, -0.40, 0.32, 5, 0, 3]),
                (1, end[0]),
            ]
            foot, toe = curve(way, s), [-55 * (1 - min(s * 4, 1)), 0, 0]
        pose[f"foot.{side}"], pose[f"toe.{side}"] = foot, toe
        swing = -math.cos(math.tau * (phase - 0.05))
        pose[f"arm.{side}"] = [
            0.05 - 0.05 * max(swing, 0),
            -0.13 - 0.27 * swing,
            -0.28 + 0.13 * swing,
        ]
    return pose


def crouched(**changes):
    pose = stand(
        pelvis=[0, 0.20, -0.60, 30, 0, 0],
        spine=[27, 0, 0],
        chest=[23, 0, 0],
        neck=[-28, 0, 0],
        head=[-42, 0, 0],
    )
    for side in SIDES:
        # The chest leans so far that its Z axis points to the front.
        pose[f"arm.{side}"] = [0.02, -0.20, 0.20]
        pose[f"elbow.{side}"] = [0.6, -0.9, -0.5]
    pose["knees"] = [0.7]
    return pose | changes


def crouch_idle(t):
    breath = wave(t)
    pose = crouched(chest=[23 - 1.2 * breath, 0, 0], head=[-42 + 1.2 * breath, 0, 0])
    pose["foot.L"], pose["toe.L"] = on_ground(0.14, -0.10, 0, 14)
    pose["foot.R"], pose["toe.R"] = on_ground(0.14, 0.20, 40, 16)
    return pose


def crouch_walk(t):
    pose = crouched(chest=[23, 0, 6 * math.cos(math.tau * t)])
    pose["pelvis"] = [0.02 * wave(t), 0.22, -0.59 - 0.008 * math.cos(2 * math.tau * t), 30, 0, 0]
    pose["pelvis"][5] = -8 * math.cos(math.tau * t)
    for side, phase in (("L", t % 1), ("R", (t + 0.5) % 1)):
        if phase < 0.5:
            s = phase / 0.5
            foot, toe = on_ground(0.13, -0.46 + 0.812 * s, 40 * s * s, 14)
        else:
            s = (phase - 0.5) / 0.5
            start, end = on_ground(0.13, 0.352, 40, 14), on_ground(0.13, -0.46, 0, 14)
            foot = [a + (b - a) * ease(s) for a, b in zip(start[0], end[0])]
            foot[2] += 0.07 * math.sin(math.pi * s)
            toe = [a * (1 - ease(min(s * 2, 1))) for a in start[1]]
        pose[f"foot.{side}"], pose[f"toe.{side}"] = foot, toe
        swing = -math.cos(math.tau * phase)
        pose[f"arm.{side}"] = [0.02, -0.20, 0.20 + 0.05 * swing]
    return pose


def climb(t):
    pose = stand(
        pelvis=[0.025 * wave(t, 0.25), 0.08, -0.13, 6, 0, 0],
        spine=[2, 0, 0],
        chest=[2, 0, 0],
        neck=[-6, 0, 0],
        head=[-14, 0, 0],
    )

    def travel(phase):
        """From the highest place, 1, down with the ladder and up again."""
        return 1 - 2 * phase if phase < 0.5 else ease(2 * phase - 1)

    for side, phase in (("L", t % 1), ("R", (t + 0.5) % 1)):
        away = 0.06 * math.sin(math.pi * max(2 * phase - 1, 0))
        # Hands and feet take turns, so that they are never level together.
        turn = (phase + 0.25) % 1
        height = travel(turn)
        reach = 0.05 * math.sin(math.pi * max(2 * turn - 1, 0))
        pose[f"foot.{side}"] = [0.12, -0.17 + away, 0.12 + 0.5 * travel(phase), 0, 0, 8]
        pose[f"arm.{side}"] = [0.0, -0.33 + reach, -0.19 + 0.5 * height]
        pose[f"elbow.{side}"] = [0.9, 0.3, -1]
        pose[f"hand.{side}"] = [-25, 0, 0]
    return pose


def keyed(keys):
    """Goes from pose to pose, and rests at none of them on the way."""
    names = list(keys[0][1])
    flat = [(at, [x for name in names for x in pose[name]]) for at, pose in keys]

    def animation(t):
        numbers = iter(curve(flat, t))
        return {name: [next(numbers) for _ in keys[0][1][name]] for name in names}

    return animation


def legs(left, right):
    pose = {}
    for side, (foot, toe) in (("L", left), ("R", right)):
        pose[f"foot.{side}"], pose[f"toe.{side}"] = foot, [toe, 0, 0]
    return pose


def arms(at, elbow=(0.6, 1, 0), hand=(0, 0, 0)):
    pose = {}
    for side in SIDES:
        pose |= {f"arm.{side}": list(at), f"elbow.{side}": list(elbow), f"hand.{side}": list(hand)}
    return pose


PUSH = (
    stand(pelvis=[0, 0, 0.0, 8, 0, 0], chest=[4, 0, 0], head=[-14, 0, 0])
    | legs(([0.10, -0.06, 0.15, 25, 0, 6], -10), ([0.10, 0.20, 0.19, 50, 0, 6], -20))
    | arms((0.14, -0.10, -0.47))
)
TUCK = (
    stand(pelvis=[0, 0.02, 0.0, 12, 0, 0], chest=[6, 0, 0], head=[-14, 0, 0])
    | legs(([0.12, -0.22, 0.42, 20, 0, 6], 0), ([0.12, 0.16, 0.33, 55, 0, 6], -5))
    | arms((0.30, -0.24, -0.18), (0.4, 1, -0.6))
)
REACH = (
    stand(pelvis=[0, 0.03, -0.05, 10, 0, 0], chest=[5, 0, 0], head=[-8, 0, 0])
    | legs(([0.12, -0.12, 0.12, 8, 0, 8], 0), ([0.12, 0.08, 0.135, 14, 0, 8], 0))
    | arms((0.28, -0.16, -0.32), (0.4, 1, -0.4))
)
HIT = (
    stand(pelvis=[0, 0.05, -0.05, -10, 0, 0], spine=[-6, 0, 0], chest=[-10, 0, 8], head=[14, 0, 0])
    | legs(([0.12, -0.05, 0.09, 0, 0, 12], 0), ([0.12, 0.05, 0.09, 0, 0, 16], 0))
    | arms((0.26, -0.26, -0.30))
)
BUCKLE = (
    stand(pelvis=[0, 0.26, -0.44, -28, 0, 0], spine=[4, 0, 0], chest=[6, 0, 6], head=[18, 0, 0])
    | legs(([0.13, -0.08, 0.09, 0, 0, 14], 0), ([0.13, 0.02, 0.09, 0, 0, 18], 0))
    | arms((0.36, -0.30, -0.10), (0.4, 1, -0.6))
)
LAND = (
    stand(pelvis=[0, 0.36, -0.80, -80, 0, 0], spine=[-2, 0, 0], chest=[-4, 0, 0], head=[12, 0, 0])
    | legs(([0.17, -0.22, 0.12, -22, 0, 18], 0), ([0.15, -0.30, 0.16, -30, 0, 14], 0))
    | arms((0.44, -0.16, 0.08), (0.2, 1, -0.6))
)
LIE = (
    stand(pelvis=[0, 0.36, -0.815, -90, 0, 0], spine=[0, 0, 0], chest=[0, 0, 0], neck=[0, 0, 0], head=[-2, 0, 24])
    | legs(([0.24, -0.34, 0.095, -62, 0, 34], 0), ([0.17, -0.12, 0.092, -8, 0, 24], 0))
    | arms((0.46, 0.045, -0.16), (0.2, 0.2, -1))
)

jump = keyed([(0, PUSH), (0.5, TUCK), (1, REACH)])
death = keyed([(0, idle(0)), (0.14, HIT), (0.38, BUCKLE), (0.66, LAND), (0.8, LIE), (1, LIE)])

WALK_DUTY, RUN_DUTY = 0.6, 1 / 6

# The pose at each time from 0 to 1, how many frames it takes, whether it
# repeats, and every how many frames there is a key.
ANIMATIONS = {
    "idle": (idle, 90, True, 5),
    "walk": (walk, 27, True, 1),
    "run": (run, 18, True, 1),
    "crouch_idle": (crouch_idle, 90, True, 5),
    "crouch_walk": (crouch_walk, 18, True, 1),
    "jump": (jump, 20, False, 2),
    "climb": (climb, 18, True, 1),
    "death": (death, 42, False, 2),
}


def turned(degrees):
    return Euler([math.radians(a) for a in degrees]).to_matrix()


def frame_of(along, hinge):
    return Matrix((along, hinge, along.cross(hinge))).transposed()


def bend_arm(pose, side):
    """How far both parts of an arm turn from where they rest."""
    mirror = Matrix.Diagonal((SIDES[side], 1, 1))
    target, hint = Vector(pose[f"arm.{side}"]), Vector(pose[f"elbow.{side}"])
    length = min(target.length, UPPER_ARM + FOREARM - 0.002)
    ahead = target.normalized()
    hint = (hint - ahead * hint.dot(ahead)).normalized()
    along = (length**2 + UPPER_ARM**2 - FOREARM**2) / (2 * length)
    elbow = ahead * along + hint * math.sqrt(max(UPPER_ARM**2 - along**2, 0))
    upper, fore = elbow.normalized(), (ahead * length - elbow).normalized()
    hinge = upper.cross(fore).normalized()
    rest = frame_of(ARM, ARM.cross(FRONT)).inverted()
    first = mirror @ frame_of(upper, hinge) @ rest @ mirror
    both = mirror @ frame_of(fore, hinge) @ rest @ mirror
    return first, first.inverted() @ both


def apply(rig, pose):
    turns, places = {}, {}
    for name in ("spine", "chest", "neck", "head"):
        turns[name] = turned(pose[name])
    pelvis = turned(pose["pelvis"][3:])
    rest = Vector((0, 0, 0.95))
    places["pelvis"] = Matrix.Translation(rest + Vector(pose["pelvis"][:3])) @ pelvis.to_4x4()
    for side, sign in SIDES.items():
        turns[f"upper_arm.{side}"], turns[f"forearm.{side}"] = bend_arm(pose, side)
        x, y, z = pose[f"hand.{side}"]
        turns[f"hand.{side}"] = turned((x, y * sign, z * sign))
        turns[f"toe.{side}"] = turned(pose[f"toe.{side}"])
        x, y, z, pitch, roll, yaw = pose[f"foot.{side}"]
        ankle = Vector((x * sign, y, z))
        turn = turned((pitch, roll * sign, 0))
        turn = turned((0, 0, yaw * sign)) @ turn
        places[f"foot_control.{side}"] = Matrix.Translation(ankle) @ turn.to_4x4()
        hip = Vector((HIP.x * sign, 0, HIP.z)) - rest
        hip = rest + Vector(pose["pelvis"][:3]) + pelvis @ hip
        # Knees bend towards the front of the pelvis, and up if the leg goes there.
        way = pelvis @ Vector((pose["knees"][0] * sign, -1, 0.35))
        leg = (ankle - hip).normalized()
        way = (way - leg * way.dot(leg)).normalized()
        places[f"knee_control.{side}"] = Matrix.Translation((hip + ankle) / 2 + way * 0.6)
    for name, turn in turns.items():
        rest = rig.data.bones[name].matrix_local.to_3x3()
        rig.pose.bones[name].matrix_basis = (rest.inverted() @ turn @ rest).to_4x4()
    for name, place in places.items():
        rest = rig.data.bones[name].matrix_local
        turn = place.to_3x3().to_4x4() @ rest.to_3x3().to_4x4()
        target = Matrix.Translation(place.translation) @ turn
        rig.pose.bones[name].matrix_basis = rest.inverted() @ target
    return list(turns), list(places)


def animate(rig):
    rig.animation_data_create()
    for name, (pose_at, frames, repeats, step) in ANIMATIONS.items():
        action = bpy.data.actions.new(name)
        action.use_fake_user = True
        rig.animation_data.action = action
        before = {}
        for frame in range(0, frames + 1, step):
            t = frame / frames
            turning, moving = apply(rig, pose_at(0 if repeats and frame == frames else t))
            for bone in turning + moving:
                posed = rig.pose.bones[bone]
                # The shorter way between two keys.
                now = posed.rotation_quaternion
                if bone in before and before[bone].dot(now) < 0:
                    posed.rotation_quaternion = -now
                before[bone] = posed.rotation_quaternion.copy()
                posed.keyframe_insert("rotation_quaternion", frame=frame + 1)
                if bone in moving:
                    posed.keyframe_insert("location", frame=frame + 1)
        action.use_frame_range = True
        action.frame_start, action.frame_end = 1, frames + 1
        action.use_cyclic = repeats
    rig.animation_data.action = bpy.data.actions["idle"]


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps, scene.frame_start, scene.frame_end = FPS, 1, 91
    picture = os.path.join(bpy.app.tempdir, "player.png")
    paint(picture)
    rig = make_rig()
    make_mesh(rig, picture)
    animate(rig)
    scene.frame_set(1)
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(FOLDER, "player.blend"), compress=True)
    bpy.ops.export_scene.gltf(
        filepath=os.path.join(FOLDER, "player.glb"),
        export_format="GLB",
        export_animation_mode="ACTIONS",
        export_def_bones=True,
        export_force_sampling=True,
    )


if __name__ == "__main__":
    main()
