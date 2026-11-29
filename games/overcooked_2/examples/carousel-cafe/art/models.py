"""Carousel Cafe models. Run: python3 models.py (writes the .obj files next to it, all textured from atlas.png)."""

import math
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, extrude, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
CANDY = A.region(0, 0, 128, 256)
CANOPY = A.region(128, 0, 384, 128)
BRASS = A.region(384, 0, 512, 64)
BULB = A.region(384, 64, 512, 128)
TRIM = A.region(128, 128, 384, 192)
HORSE = A.region(128, 192, 384, 320)
HORSE_SIDE = A.region(132, 196, 148, 212)
SACK = A.region(0, 256, 128, 384)
FLOSS = A.region(384, 128, 512, 256)
CONE = A.region(384, 256, 512, 384)
TUB = A.region(0, 384, 256, 512)
DECK = A.region(256, 384, 512, 512)


def out(mesh, name):
    mesh.write(os.path.join(here, name + ".obj"), name)


def sugar_bag():
    prof = [(0.0, 0.0), (0.15, 0.0), (0.18, 0.04), (0.19, 0.14), (0.17, 0.24), (0.1, 0.3), (0.05, 0.31), (0.07, 0.36),
            (0.09, 0.39), (0.0, 0.4)]
    m = lathe(prof, SACK, seg=24, radius=lambda th, j: 1.0 + (0.12 * math.cos(2 * th) if 2 <= j <= 4 else 0.0))
    tie = lathe([(0.055, 0.0), (0.06, 0.02), (0.055, 0.04)], CANOPY, seg=16).move(0, 0.3, 0)
    m.add(tie)
    return m


def floss():
    m = Mesh()
    blobs = [(0.0, 0.1, 0.0, 0.11), (0.08, 0.13, 0.03, 0.08), (-0.07, 0.14, -0.02, 0.085), (0.02, 0.19, -0.06, 0.075),
             (-0.02, 0.2, 0.06, 0.07), (0.0, 0.24, 0.0, 0.07)]
    for x, y, z, r in blobs:
        m.add(sphere(r, FLOSS, seg=14, rings=8).move(x, y - r, z))
    return m


def floss_cone():
    m = lathe([(0.0, 0.0), (0.06, 0.2), (0.065, 0.21), (0.0, 0.21)], CONE, seg=16)
    m.add(floss().move(0, 0.12, 0))
    return m


def spinner():
    prof = [(0.0, 0.0), (0.3, 0.0), (0.34, 0.05), (0.38, 0.3), (0.42, 0.33), (0.4, 0.36), (0.34, 0.34), (0.3, 0.12),
            (0.0, 0.12)]
    m = lathe(prof, TUB, seg=32)
    m.add(cylinder(0.035, 0.32, BRASS, seg=10).move(0, 0.1, 0))
    m.add(sphere(0.06, BRASS, seg=10, rings=6).move(0, 0.4, 0))
    return m


def hub():
    m = cylinder(0.11, 2.3, CANDY, seg=20, caps=False)
    m.add(lathe([(0.32, 0.0), (0.3, 0.06), (0.12, 0.1)], BRASS, seg=24))
    canopy = lathe([(0.78, 0.0), (0.0, 0.55)], CANOPY, seg=32)
    m.add(canopy.move(0, 2.25, 0))
    m.add(lathe([(0.0, 0.0), (0.78, 0.0)], TRIM, seg=32).move(0, 2.25, 0))
    m.add(lathe([(0.79, -0.16), (0.8, 0.0)], TRIM, seg=32, lift=lambda th, j: (0.05 * (1 + math.cos(16 * th)) if j == 0 else 0.0)).move(0, 2.25, 0))
    m.add(sphere(0.09, BRASS, seg=12, rings=8).move(0, 2.76, 0))
    return m


def bulbs():
    m = Mesh()
    for k in range(16):
        th = 2 * math.pi * k / 16
        m.add(sphere(0.045, BULB, seg=8, rings=6).move(0.8 * math.cos(th), 2.06, 0.8 * math.sin(th)))
    return m


HORSE_SHAPE = [
    (-0.42, 0.06), (-0.36, -0.02), (-0.3, -0.2), (-0.26, -0.2), (-0.26, 0.0), (-0.2, -0.03), (-0.16, -0.24),
    (-0.12, -0.24), (-0.1, -0.02), (0.12, -0.02), (0.2, -0.2), (0.24, -0.19), (0.2, 0.0), (0.26, -0.02), (0.36, -0.16),
    (0.4, -0.13), (0.32, 0.06), (0.36, 0.2), (0.42, 0.3), (0.52, 0.32), (0.56, 0.38), (0.46, 0.48), (0.42, 0.57),
    (0.37, 0.5), (0.26, 0.4), (0.2, 0.2), (-0.3, 0.18), (-0.44, 0.24), (-0.52, 0.16),
]


def horse():
    shape = [(x, y + 0.24) for x, y in HORSE_SHAPE]
    m = extrude(shape, 0.16, HORSE, side_region=HORSE_SIDE)
    saddle = box(0.2, 0.05, 0.2, CANOPY).move(0.02, 0.42, 0)
    m.add(saddle)
    m.add(cylinder(0.03, 1.4, BRASS, seg=10, caps=True).move(0.04, -0.4, 0))
    return m


def horse_base():
    m = lathe([(0.0, 0.0), (0.3, 0.0), (0.32, 0.06), (0.26, 0.1), (0.0, 0.1)], DECK, seg=20)
    m.add(cylinder(0.03, 0.9, BRASS, seg=10).move(0, 0.1, 0))
    return m


def balloon():
    prof = [(0.0, 0.0), (0.03, 0.01), (0.12, 0.08), (0.2, 0.2), (0.22, 0.32), (0.18, 0.44), (0.1, 0.5), (0.0, 0.52)]
    m = lathe(prof, CANOPY, seg=24)
    m.add(lathe([(0.0, -0.03), (0.03, 0.0), (0.0, 0.01)], TRIM, seg=8))
    m.add(cylinder(0.006, 0.7, HORSE, seg=6, caps=False).move(0, -0.72, 0))
    return m


if __name__ == "__main__":
    out(sugar_bag(), "sugar-bag")
    out(floss(), "floss")
    out(floss_cone(), "floss-cone")
    out(spinner(), "spinner")
    out(hub(), "hub")
    out(bulbs(), "bulbs")
    out(horse(), "horse")
    out(horse_base(), "horse-base")
    out(balloon(), "balloon")
