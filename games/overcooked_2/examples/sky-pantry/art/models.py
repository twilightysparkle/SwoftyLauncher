"""Sky Pantry models. Run: python3 models.py (writes the .obj files next to it, all textured from atlas.png).

Render the atlas with `magick -background none atlas.svg atlas.png`. Every food is built with its bottom at y=0.
"""

import math
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, extrude, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
TROUT = A.region(0, 0, 256, 128)
FIN = A.region(256, 0, 384, 128)
FLESH = A.region(384, 0, 512, 128)
SMOKED = A.region(0, 128, 256, 256)
SKIN = A.region(256, 128, 384, 256)
BERRY = A.region(384, 128, 512, 256)
CUT = A.region(0, 256, 128, 384)
LEAF = A.region(128, 256, 256, 384)
BRASS = A.region(256, 256, 384, 384)
COPPER = A.region(384, 256, 512, 384)
IRON = A.region(0, 384, 128, 512)
EMBER = A.region(128, 384, 256, 512)
WOOD = A.region(256, 384, 384, 512)
DARK = A.region(384, 384, 512, 512)


def out(mesh, name):
    mesh.write(os.path.join(here, name + ".obj"), name)


def ground(m):
    lo = min(p[1] for p in m.p)
    return m.move(0, -lo, 0)


def trout():
    r = 0.085
    body = sphere(r, TROUT, seg=28, rings=14)

    def shape(p):
        x, y, z = p
        y -= r
        t = x / r
        k = 1.0 - 0.62 * max(0.0, -t) ** 1.4 if t < 0 else 1.0 - 0.25 * t ** 2
        return (x * 2.6, r + y * k * 0.95, z * k * 0.62)

    body.map(shape)
    tail = extrude([(0.0, 0.0), (-0.12, 0.09), (-0.09, 0.0), (-0.12, -0.09)], 0.018, FIN).move(-0.2, r, 0)
    dorsal = extrude([(-0.07, 0.0), (0.05, 0.0), (-0.04, 0.07)], 0.014, FIN).move(0.0, r * 1.78, 0)
    m = Mesh().add(body).add(tail).add(dorsal)
    for side in (-1, 1):
        fin = extrude([(0.0, 0.0), (-0.07, -0.03), (-0.05, 0.02)], 0.01, FIN).rot_y(side * 25).move(0.1, r * 0.7, side * 0.05)
        m.add(fin)
        m.add(sphere(0.019, DARK, seg=10, rings=6).move(0.17, r * 1.12 - 0.019, side * 0.035))
    return ground(m)


def fillet_shape(length, width):
    pts = []
    n = 14
    for i in range(n):
        a = math.pi * 2 * i / n
        x = length / 2 * math.cos(a)
        w = width / 2 * math.sin(a) * (1.0 - 0.35 * max(0.0, -math.cos(a)))
        pts.append((x, w))
    return pts


def slab(length, width, thick, top, side):
    s = extrude(fillet_shape(length, width), thick, top, side)
    return s.rot_x(90).move(0, thick / 2, 0)


def trout_chopped():
    m = Mesh()
    m.add(slab(0.26, 0.12, 0.068, FLESH, SKIN).rot_y(12).move(0.0, 0.0, 0.065))
    m.add(slab(0.24, 0.11, 0.068, FLESH, SKIN).rot_y(-10).move(0.02, 0.0, -0.065))
    return ground(m)


def trout_smoked():
    m = Mesh()
    m.add(slab(0.25, 0.12, 0.072, SMOKED, COPPER).rot_y(20).move(-0.01, 0.0, 0.06))
    m.add(slab(0.23, 0.11, 0.072, SMOKED, COPPER).rot_y(-16).move(0.02, 0.0, -0.06))
    for k, (x, z) in enumerate([(-0.04, 0.0), (0.0, 0.03), (0.04, -0.01)]):
        leaf = extrude([(0.0, 0.0), (0.03, 0.012), (0.06, 0.0), (0.03, -0.012)], 0.006, LEAF).rot_x(90).rot_y(40 + 70 * k)
        m.add(leaf.move(x, 0.078, z))
    return ground(m)


def berry(r):
    prof = [(r * math.sin(math.pi * k / 10), -r * math.cos(math.pi * k / 10)) for k in range(11)]
    return lathe(prof, BERRY, seg=20, radius=lambda th, j: 1.0 + 0.07 * math.sin(6 * th) * math.sin(math.pi * j / 10)).move(0, r, 0)


def sepals(r, y):
    m = Mesh()
    for k in range(5):
        a = 72 * k + 10
        leaf = extrude([(0.0, 0.0), (r * 0.6, 0.016), (r * 1.25, 0.0), (r * 0.6, -0.016)], 0.006, LEAF).rot_x(90)
        m.add(leaf.rot_z(12).rot_y(a).move(0, y, 0))
    return m


def cloudberry():
    m = Mesh()
    for (x, z, r) in [(-0.07, 0.03, 0.068), (0.065, 0.035, 0.062), (0.0, -0.06, 0.066)]:
        m.add(sepals(r, 0.004).move(x, 0, z))
        m.add(berry(r).move(x, 0.006, z))
    stem = cylinder(0.009, 0.1, LEAF, seg=6, caps=False).rot_z(18).move(0.0, 0.11, -0.01)
    m.add(stem)
    leaf = extrude([(0.0, 0.0), (0.05, 0.035), (0.11, 0.0), (0.05, -0.035)], 0.008, LEAF).rot_z(30).move(0.02, 0.18, -0.01)
    m.add(leaf)
    return ground(m)


def half_berry(r):
    prof = [(r * math.sin(math.pi * k / 10), -r * math.cos(math.pi * k / 10)) for k in range(6)]
    m = lathe(prof, BERRY, seg=18).move(0, r, 0)
    m.add(disc(r, r, CUT, seg=18, up=True))
    return m


def cloudberry_chopped():
    base = lathe([(0.0, 0.0), (0.17, 0.0), (0.16, 0.02), (0.1, 0.03), (0.0, 0.032)], CUT, seg=24)
    m = Mesh().add(base)
    for (x, z, r, tilt) in [(-0.07, 0.04, 0.058, 8), (0.06, 0.05, 0.055, -10), (0.0, -0.065, 0.058, 6), (0.08, -0.04, 0.05, 12), (-0.08, -0.04, 0.05, -6)]:
        m.add(half_berry(r).rot_x(tilt).move(x, 0.012, z))
    return ground(m)


def smokebox():
    m = Mesh()
    m.add(lathe([(0.0, 0.0), (0.27, 0.0), (0.29, 0.03), (0.27, 0.05)], IRON, seg=24))
    drum = lathe([(0.25, 0.04), (0.28, 0.07), (0.29, 0.2), (0.285, 0.28), (0.305, 0.295), (0.31, 0.31), (0.28, 0.312)], BRASS, seg=28)
    m.add(drum)
    m.add(disc(0.28, 0.27, IRON, seg=28))
    for k in range(5):
        x = -0.2 + 0.1 * k
        w = 2 * math.sqrt(max(0.0, 0.27 ** 2 - x * x))
        m.add(box(0.018, 0.014, w, IRON).move(x, 0.29, 0))
    for y in (0.1, 0.22):
        m.add(lathe([(0.292, y - 0.012), (0.3, y), (0.292, y + 0.012)], COPPER, seg=28))
    m.add(box(0.22, 0.13, 0.03, BRASS, sides={"+z": COPPER}).move(0, 0.05, 0.27))
    m.add(cylinder(0.045, 0.012, EMBER, seg=16).rot_x(90).move(0, 0.115, 0.3))
    m.add(lathe([(0.056, -0.01), (0.064, 0.0), (0.056, 0.01)], BRASS, seg=16).rot_x(90).move(0, 0.115, 0.3))
    m.add(cylinder(0.012, 0.09, WOOD, seg=6).rot_z(90).move(0.045, 0.085, 0.3))
    for side in (-1, 1):
        m.add(cylinder(0.014, 0.05, BRASS, seg=6).rot_z(90).move(side * 0.31, 0.22, 0.0))
    return m


def smoke_lid():
    lid = lathe([(0.0, 0.0), (0.3, 0.0), (0.28, 0.05), (0.19, 0.09), (0.0, 0.1)], BRASS, seg=28)
    lid.add(cylinder(0.025, 0.04, WOOD, seg=8).move(0, 0.1, 0))
    return lid.move(0, 0, 0.3)


def smoke_chimney():
    m = cylinder(0.05, 0.42, BRASS, seg=14, caps=False)
    m.add(lathe([(0.05, 0.42), (0.085, 0.44), (0.085, 0.47), (0.05, 0.47)], COPPER, seg=14))
    m.add(lathe([(0.065, 0.12), (0.072, 0.13), (0.065, 0.14)], COPPER, seg=14))
    return m


def puff():
    return sphere(0.08, A.region(0, 0, 1, 1), seg=10, rings=6)


if __name__ == "__main__":
    out(trout(), "trout")
    out(trout_chopped(), "trout-chopped")
    out(trout_smoked(), "trout-smoked")
    out(cloudberry(), "cloudberry")
    out(cloudberry_chopped(), "cloudberry-chopped")
    out(smokebox(), "smokebox")
    out(smoke_lid(), "smoke-lid")
    out(smoke_chimney(), "smoke-chimney")
    out(puff(), "puff")
