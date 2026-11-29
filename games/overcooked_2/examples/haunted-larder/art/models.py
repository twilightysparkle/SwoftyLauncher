"""Haunted Larder models. Run: python3 models.py (writes the .obj files next to it, all textured from atlas.png)."""

import math
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
SKIN = A.region(0, 0, 256, 256)
FLESH = A.region(256, 0, 384, 128)
STEM = A.region(384, 0, 512, 128)
EYE = A.region(256, 128, 512, 256)
IRON = A.region(0, 256, 128, 384)
BREW = A.region(128, 256, 256, 384)
GHOST = A.region(256, 256, 512, 512)
WAX = A.region(0, 384, 128, 512)
FLAME = A.region(128, 384, 256, 448)
STONE = A.region(128, 448, 256, 512)


def out(mesh, name):
    mesh.write(os.path.join(here, name + ".obj"), name)


def pumpkin():
    r, h = 0.21, 0.3
    prof = [(0.0, 0.0)]
    for k in range(1, 12):
        a = math.pi * k / 12
        prof.append((r * math.sin(a), h * (1 - math.cos(a)) / 2))
    prof.append((0.025, h - 0.01))
    prof.append((0.0, h - 0.035))
    m = lathe(prof, SKIN, seg=48, radius=lambda th, j: 1.0 - 0.09 * (1 - math.cos(8 * th)) / 2)
    stem = cylinder(0.022, 0.08, STEM, seg=8).rot_z(-12).move(0.0, h - 0.04, 0.0)
    m.add(stem)
    return m


def pumpkin_chopped():
    m = Mesh()
    rng = [(0.07, 0.0, 0.03, 20), (-0.06, 0.0, 0.05, -15), (0.0, 0.0, -0.07, 60), (0.02, 0.07, 0.0, 35)]
    for x, y, z, rot in rng:
        chunk = box(0.09, 0.07, 0.07, FLESH, sides={"+y": SKIN}).rot_y(rot).move(x, y, z)
        m.add(chunk)
    return m


def eyeball():
    return sphere(0.12, EYE, seg=28, rings=16).rot_y(90)


def cauldron():
    prof = [(0.0, 0.08), (0.2, 0.09), (0.33, 0.16), (0.4, 0.28), (0.4, 0.4), (0.36, 0.5), (0.38, 0.53), (0.42, 0.55),
            (0.4, 0.58), (0.34, 0.57), (0.33, 0.5)]
    m = lathe(prof, IRON, seg=32)
    m.add(disc(0.33, 0.49, BREW, seg=32))
    for k in range(3):
        leg = box(0.07, 0.12, 0.07, IRON).move(0.2, 0.0, 0.0).rot_y(120 * k + 30)
        m.add(leg)
    for k, (x, z, r) in enumerate([(0.1, 0.05, 0.05), (-0.12, -0.06, 0.04), (0.02, -0.14, 0.035)]):
        m.add(sphere(r, BREW, seg=10, rings=6).move(x, 0.47, z))
    return m


def ghost():
    prof = [(0.44, 0.0), (0.42, 0.12), (0.4, 0.35), (0.38, 0.55), (0.34, 0.72), (0.27, 0.86), (0.17, 0.95),
            (0.07, 1.0), (0.0, 1.01)]

    def hem(th, j):
        return 0.07 * math.sin(7 * th) if j == 0 else (0.03 * math.sin(7 * th) if j == 1 else 0.0)

    m = lathe(prof, GHOST, seg=42, lift=hem).rot_y(90)
    for side in (-1, 1):
        arm = lathe([(0.0, 0.0), (0.09, 0.02), (0.1, 0.12), (0.07, 0.24), (0.0, 0.26)], GHOST, seg=12)
        arm.rot_z(-side * 70).move(side * 0.36, 0.5, 0.05)
        m.add(arm)
    return m


def candle():
    m = cylinder(0.055, 0.26, WAX, seg=14)
    m.add(lathe([(0.0, 0.0), (0.12, 0.0), (0.13, 0.02), (0.09, 0.03), (0.06, 0.03)], IRON, seg=16).move(0, -0.03, 0))
    m.add(cylinder(0.006, 0.03, IRON, seg=6, caps=False).move(0, 0.26, 0))
    return m


def flame():
    prof = [(0.0, 0.0), (0.03, 0.025), (0.034, 0.05), (0.02, 0.09), (0.0, 0.12)]
    return lathe(prof, FLAME, seg=12)


if __name__ == "__main__":
    out(pumpkin(), "pumpkin")
    out(pumpkin_chopped(), "pumpkin-chopped")
    out(eyeball(), "eyeball")
    out(cauldron(), "cauldron")
    out(ghost(), "ghost")
    out(candle(), "candle")
    out(flame(), "flame")
