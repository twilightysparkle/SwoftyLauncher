"""Dungeon Larder models. Run: python3 models.py (writes the .obj files next to it, all textured from atlas.png)."""

import math
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
CAP = A.region(0, 0, 256, 128)
STEM = A.region(256, 0, 384, 128)
GILLS = A.region(384, 0, 512, 128)
TURNIP = A.region(0, 128, 256, 256)
LEAF = A.region(256, 128, 384, 256)
GRUEL = A.region(384, 128, 512, 256)
STEW = A.region(0, 256, 128, 384)
CHUNK = A.region(128, 256, 256, 384)
IRON = A.region(256, 256, 384, 384)
COAL = A.region(384, 256, 512, 384)
STONE = A.region(128, 384, 256, 512)
SLICE = A.region(256, 384, 384, 512)
BUBBLE = A.region(384, 384, 512, 512)
ROOT = A.region(0, 384, 128, 512)


def out(mesh, name):
    mesh.write(os.path.join(here, name + ".obj"), name)


def glowcap():
    stem = lathe([(0.0, 0.0), (0.06, 0.0), (0.055, 0.03), (0.045, 0.09), (0.05, 0.14), (0.0, 0.15)], STEM, seg=16)
    under = lathe([(0.05, 0.13), (0.12, 0.12), (0.17, 0.13), (0.175, 0.14)], GILLS, seg=28)
    cap = lathe([(0.175, 0.14), (0.17, 0.17), (0.15, 0.21), (0.11, 0.245), (0.06, 0.265), (0.0, 0.27)], CAP, seg=28,
                radius=lambda th, j: 1.0 + 0.04 * math.sin(5 * th))
    m = Mesh().add(stem).add(under).add(cap)
    for k, (a, r, s) in enumerate([(0.4, 0.11, 0.022), (2.2, 0.12, 0.018), (3.9, 0.1, 0.02), (5.3, 0.06, 0.016), (1.3, 0.05, 0.014)]):
        y = 0.27 - (r / 0.175) ** 2 * 0.12
        m.add(sphere(s, BUBBLE, seg=8, rings=5).scale(1.0, 0.5, 1.0).move(r * math.cos(a), y - s * 0.3, r * math.sin(a)))
    small = Mesh().add(lathe([(0.0, 0.0), (0.03, 0.0), (0.025, 0.06), (0.0, 0.065)], STEM, seg=10))
    small.add(lathe([(0.08, 0.06), (0.07, 0.085), (0.04, 0.105), (0.0, 0.11)], CAP, seg=16))
    small.add(lathe([(0.02, 0.055), (0.08, 0.06)], GILLS, seg=16))
    m.add(small.rot_z(18).move(0.13, 0.0, 0.06))
    return m


def glowcap_chopped():
    m = Mesh()
    for k, (x, z, rot) in enumerate([(-0.08, 0.02, 10), (0.0, -0.05, 70), (0.08, 0.03, -20), (0.01, 0.08, 120)]):
        s = cylinder(0.075, 0.06, CAP, seg=16, cap_region=SLICE).scale(1.0, 1.0, 0.55).rot_y(rot).move(x, 0.0, z)
        m.add(s)
    m.add(cylinder(0.04, 0.03, STEM, seg=10, cap_region=SLICE).rot_z(90).move(0.02, 0.07, 0.0))
    return m


def mound(region, r=0.17, h=0.1):
    prof = [(0.0, 0.0), (r, 0.0), (r * 1.02, h * 0.3), (r * 0.85, h * 0.75), (r * 0.5, h * 0.97), (0.0, h)]
    return lathe(prof, region, seg=24, radius=lambda th, j: 1.0 + 0.07 * math.sin(4 * th + j))


def glowcap_stewed():
    m = mound(GRUEL, 0.17, 0.09)
    for (x, z, s) in [(0.05, 0.03, 0.03), (-0.06, -0.02, 0.025), (0.0, -0.08, 0.02), (-0.03, 0.07, 0.022)]:
        m.add(sphere(s, BUBBLE, seg=8, rings=5).move(x, 0.06, z))
    for (x, z, rot) in [(0.08, -0.05, 30), (-0.09, 0.05, -50)]:
        m.add(cylinder(0.04, 0.02, CAP, seg=12, cap_region=SLICE).scale(1.0, 1.0, 0.55).rot_x(25).rot_y(rot).move(x, 0.065, z))
    return m


def turnip():
    prof = [(0.0, -0.06), (0.012, -0.03), (0.04, 0.0), (0.1, 0.04), (0.14, 0.1), (0.15, 0.15), (0.13, 0.2), (0.08, 0.235),
            (0.03, 0.25), (0.0, 0.252)]
    m = lathe(prof, TURNIP, seg=24).move(0, 0.06, 0)
    m.add(cylinder(0.005, 0.07, ROOT, seg=5, caps=False).move(0, -0.06, 0).move(0, 0.06, 0))
    for k in range(5):
        a = 360.0 * k / 5 + 15
        leaf = Mesh()
        u0, v0, u1, v1 = LEAF
        pts = [(0.0, 0.0), (0.04, 0.09), (0.035, 0.2), (0.0, 0.26), (-0.035, 0.2), (-0.04, 0.09)]
        idx = [leaf.vert((p[0], p[1], 0.0), (u0 + (u1 - u0) * (p[0] + 0.05) / 0.1, v0 + (v1 - v0) * p[1] / 0.26)) for p in pts]
        for i in range(1, len(pts) - 1):
            leaf.tri(idx[0], idx[i], idx[i + 1])
            leaf.tri(idx[0], idx[i + 1], idx[i])
        leaf.flat.update(idx)
        m.add(leaf.rot_x(-28 + (k % 2) * 10).rot_y(a).move(0, 0.3, 0))
        m.add(cylinder(0.008, 0.06, LEAF, seg=5, caps=False).rot_x(-20).rot_y(a).move(0, 0.29, 0))
    return m


def turnip_chopped():
    m = Mesh()
    for (x, z, rot, r) in [(-0.07, 0.03, 15, 0.08), (0.03, -0.05, 60, 0.075), (0.08, 0.04, -25, 0.07), (-0.01, 0.08, 110, 0.065)]:
        m.add(cylinder(r, 0.06, TURNIP, seg=18, cap_region=SLICE).scale(1.0, 1.0, 0.8).rot_y(rot).move(x, 0.0, z))
    for k in range(3):
        a = 360.0 * k / 3 + 40
        m.add(cylinder(0.008, 0.07, LEAF, seg=5, caps=False).rot_x(-60).rot_y(a).move(-0.1, 0.055, -0.06))
    return m


def turnip_stewed():
    m = mound(STEW, 0.17, 0.08)
    for (x, z, rot) in [(0.06, 0.02, 20), (-0.05, -0.04, 65), (-0.02, 0.07, 10), (0.05, -0.07, 40), (-0.08, 0.02, 80)]:
        m.add(box(0.06, 0.05, 0.06, CHUNK).rot_y(rot).rot_x(15).move(x, 0.045, z))
    m.add(sphere(0.022, BUBBLE, seg=8, rings=5).move(0.0, 0.07, 0.0))
    return m


def stewpot():
    m = Mesh()
    ring = lathe([(0.26, 0.0), (0.33, 0.0), (0.34, 0.06), (0.3, 0.1), (0.24, 0.09)], STONE, seg=12)
    m.add(ring)
    m.add(disc(0.25, 0.05, COAL, seg=16))
    for k in range(7):
        a = 2 * math.pi * k / 7
        m.add(sphere(0.05, COAL, seg=8, rings=5).scale(1.0, 0.6, 1.0).move(0.16 * math.cos(a), 0.05, 0.16 * math.sin(a)))
    pot = lathe([(0.0, 0.1), (0.16, 0.11), (0.27, 0.17), (0.32, 0.27), (0.32, 0.38), (0.29, 0.46), (0.3, 0.49),
                 (0.33, 0.5), (0.31, 0.53), (0.27, 0.52), (0.26, 0.47)], IRON, seg=28)
    m.add(pot)
    m.add(disc(0.25, 0.2, COAL, seg=28))
    for side in (-1, 1):
        lug = lathe([(0.035, 0.0), (0.05, 0.015), (0.035, 0.03)], IRON, seg=10).rot_z(90).move(side * 0.33, 0.42, 0)
        m.add(lug)
        m.add(torus_ring(0.05, 0.012).rot_z(90).move(side * 0.37, 0.42, 0))
    return m


def torus_ring(r, t, seg=14, sides=6):
    prof = [(r + t * math.cos(2 * math.pi * k / sides), t * math.sin(2 * math.pi * k / sides)) for k in range(sides + 1)]
    return lathe(prof, IRON, seg)


if __name__ == "__main__":
    out(glowcap(), "glowcap")
    out(glowcap_chopped(), "glowcap-chopped")
    out(glowcap_stewed(), "glowcap-stewed")
    out(turnip(), "turnip")
    out(turnip_chopped(), "turnip-chopped")
    out(turnip_stewed(), "turnip-stewed")
    out(stewpot(), "stewpot")
