"""Clockwork Pastry models. Run: python3 models.py (writes the .obj files next to it, all textured from atlas.png)."""

import math
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, extrude, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
DOUGH = A.region(0, 0, 128, 128)
CRUST = A.region(128, 0, 256, 128)
CRUST_DARK = A.region(256, 0, 384, 128)
CRUMB = A.region(384, 0, 512, 128)
CHERRY = A.region(0, 128, 128, 256)
FLESH = A.region(128, 128, 256, 256)
STEM = A.region(256, 128, 384, 256)
CREAM = A.region(384, 128, 512, 256)
BRASS = A.region(0, 256, 128, 384)
BRASS_DARK = A.region(128, 256, 256, 384)
WOOD = A.region(256, 256, 384, 384)
WOOD_LIGHT = A.region(384, 256, 512, 384)
COALS = A.region(0, 384, 128, 512)
IRON = A.region(128, 384, 256, 512)
ENAMEL = A.region(256, 384, 384, 512)
DIAL = A.region(384, 384, 512, 512)


def out(mesh, name):
    mesh.write(os.path.join(here, name + ".obj"), name)


def ring(r_mid, r_tube, y, region, seg=32, tube=8):
    prof = []
    for k in range(tube + 1):
        a = -math.pi / 2 + 2 * math.pi * k / tube
        prof.append((r_mid + r_tube * math.cos(a), y + r_tube * math.sin(a)))
    return lathe(prof, region, seg)


def gear(r, teeth, depth, region, side=None, hole=0.0):
    pts = []
    n = teeth * 4
    for i in range(n):
        a = 2 * math.pi * i / n
        rr = r if (i % 4) in (1, 2) else r * 0.82
        pts.append((rr * math.cos(a), rr * math.sin(a)))
    return extrude(pts, depth, region, side or region)


def dough():
    prof = [(0.0, 0.0), (0.12, 0.0), (0.165, 0.025), (0.18, 0.06), (0.17, 0.11), (0.13, 0.155), (0.07, 0.18), (0.0, 0.19)]
    return lathe(prof, DOUGH, seg=28, radius=lambda th, j: 1.0 + 0.05 * math.sin(3 * th + 0.4 * j))


def dough_baked():
    prof = [(0.0, 0.0), (0.16, 0.0), (0.2, 0.03), (0.21, 0.08), (0.2, 0.13), (0.16, 0.18), (0.09, 0.215), (0.0, 0.225)]
    m = lathe(prof, CRUST, seg=32, radius=lambda th, j: 1.0 + 0.025 * math.sin(6 * th))
    for k in range(3):
        cut = box(0.2, 0.025, 0.035, CRUMB).rot_y(60 * k).move(0, 0.205, 0)
        m.add(cut)
    m.add(lathe([(0.0, 0.226), (0.06, 0.224), (0.0, 0.233)], CRUMB, seg=12))
    return m


def cherry_one():
    m = sphere(0.095, CHERRY, seg=18, rings=10).scale(1.0, 0.92, 1.0)
    m.add(cylinder(0.009, 0.13, STEM, seg=6, caps=False).rot_z(-14).move(0.0, 0.16, 0.0))
    return m


def cherry():
    m = Mesh()
    m.add(cherry_one().move(-0.075, 0.0, 0.0))
    m.add(cherry_one().rot_y(180).move(0.085, 0.0, 0.025))
    leaf = extrude([(0.0, 0.0), (0.05, 0.02), (0.1, 0.0), (0.05, -0.02)], 0.01, STEM).rot_x(90).rot_z(20).move(0.0, 0.3, 0.0)
    m.add(leaf)
    m.add(cylinder(0.012, 0.03, STEM, seg=6).move(0.0, 0.27, 0.0))
    return m


def cherry_half(rot):
    prof = [(0.0, 0.0), (0.045, 0.004), (0.068, 0.025), (0.072, 0.05), (0.072, 0.065)]
    m = lathe(prof, CHERRY, seg=16)
    m.add(disc(0.072, 0.065, FLESH, seg=16, up=True))
    return m.rot_y(rot)


def cherry_chopped():
    m = Mesh()
    for (x, z, rot) in [(-0.07, -0.03, 0), (0.07, -0.04, 40), (0.0, 0.07, 80), (0.02, -0.0, 20)]:
        h = cherry_half(rot)
        if x == 0.02:
            h = h.rot_x(18).move(0.0, 0.04, 0.0)
        m.add(h.move(x, 0.0, z))
    return m


def cream():
    prof = [(0.0, 0.0), (0.1, 0.0), (0.12, 0.02), (0.125, 0.12), (0.11, 0.17), (0.075, 0.2), (0.08, 0.235), (0.0, 0.24)]
    m = lathe(prof, ENAMEL, seg=24)
    m.add(ring(0.08, 0.012, 0.235, BRASS, seg=24, tube=6))
    m.add(ring(0.126, 0.01, 0.06, BRASS, seg=24, tube=6))
    m.add(disc(0.075, 0.236, CREAM, seg=18))
    handle = ring(0.05, 0.01, 0.0, BRASS, seg=16, tube=5).rot_x(90).move(0.13, 0.14, 0.0)
    m.add(handle)
    return m


def cream_whipped():
    m = Mesh()
    for k in range(6):
        a = 2 * math.pi * k / 6
        lobe = sphere(0.06, CREAM, seg=12, rings=8).scale(1.0, 0.9, 1.0).move(0.075 * math.cos(a), 0.0, 0.075 * math.sin(a))
        m.add(lobe)
    for k in range(5):
        a = 2 * math.pi * k / 5 + 0.3
        lobe = sphere(0.05, CREAM, seg=12, rings=8).move(0.045 * math.cos(a), 0.06, 0.045 * math.sin(a))
        m.add(lobe)
    tip = lathe([(0.0, 0.1), (0.045, 0.11), (0.035, 0.15), (0.015, 0.18), (0.0, 0.19)], CREAM, seg=16,
                radius=lambda th, j: 1.0 + 0.12 * math.sin(5 * th + j))
    m.add(tip)
    return m


def clock_oven():
    m = Mesh()
    m.add(cylinder(0.36, 0.05, BRASS_DARK, seg=32, cap_region=BRASS_DARK))
    m.add(ring(0.36, 0.025, 0.05, BRASS, seg=32))
    m.add(cylinder(0.3, 0.1, IRON, seg=28, caps=False).move(0, 0.05, 0))
    m.add(disc(0.3, 0.13, COALS, seg=28))
    for k in range(6):
        bar = box(0.6, 0.015, 0.025, IRON).move(0, 0.135, -0.25 + 0.1 * k)
        m.add(bar)
    m.add(ring(0.31, 0.02, 0.145, BRASS, seg=32))
    for k in range(4):
        a = math.pi / 4 + k * math.pi / 2
        m.add(cylinder(0.03, 0.06, BRASS, seg=10).move(0.33 * math.cos(a), -0.0, 0.33 * math.sin(a)))
    return m


def oven_back():
    m = Mesh()
    m.add(box(0.7, 0.42, 0.06, WOOD).move(0, 0.0, 0))
    m.add(box(0.74, 0.04, 0.08, BRASS).move(0, 0.42, 0))
    m.add(cylinder(0.2, 0.04, BRASS, seg=28, cap_region=DIAL).rot_x(-90).move(0, 0.46, -0.035))
    m.add(ring(0.2, 0.02, 0.0, BRASS, seg=28, tube=6).rot_x(-90).move(0, 0.46, -0.075))
    m.add(cylinder(0.025, 0.12, BRASS, seg=8).move(-0.27, 0.42, 0.0))
    m.add(sphere(0.035, BRASS, seg=10, rings=6).move(-0.27, 0.53, 0.0))
    m.add(cylinder(0.025, 0.12, BRASS, seg=8).move(0.27, 0.42, 0.0))
    m.add(sphere(0.035, BRASS, seg=10, rings=6).move(0.27, 0.53, 0.0))
    return m


def dial_hand():
    m = extrude([(-0.012, -0.03), (0.012, -0.03), (0.008, 0.15), (0.0, 0.17), (-0.008, 0.15)], 0.012, IRON)
    m.add(cylinder(0.022, 0.016, BRASS, seg=12).rot_x(-90).move(0, 0, -0.008))
    return m


def small_gear():
    m = gear(0.13, 12, 0.03, BRASS, BRASS_DARK)
    m.add(cylinder(0.03, 0.05, BRASS_DARK, seg=10).rot_x(-90).move(0, 0, -0.025))
    for k in range(4):
        spoke = box(0.02, 0.18, 0.035, BRASS_DARK).move(0, -0.09, 0).rot_z(45 + 90 * k)
        m.add(spoke)
    return m


def whisk_stand():
    m = Mesh()
    m.add(box(0.62, 0.035, 0.62, WOOD_LIGHT))
    m.add(lathe([(0.0, 0.03), (0.14, 0.035), (0.22, 0.07), (0.26, 0.12), (0.255, 0.125), (0.0, 0.11)], BRASS, seg=28))
    return m


def whisk_arm():
    m = Mesh()
    m.add(cylinder(0.03, 0.5, BRASS_DARK, seg=10).move(0.0, 0.0, 0.0))
    m.add(box(0.06, 0.06, 0.34, BRASS).move(0, 0.5, -0.14))
    m.add(small_gear().scale(0.6).rot_y(90).move(0.04, 0.53, 0.0))
    return m


def whisk_beater():
    m = Mesh()
    m.add(cylinder(0.012, 0.18, IRON, seg=6).move(0, 0.0, 0))
    for k in range(4):
        loop = ring(0.055, 0.006, 0.0, IRON, seg=16, tube=4).rot_x(90).rot_y(45 * k).move(0, 0.0, 0)
        m.add(loop)
    return m


def crank():
    m = Mesh()
    m.add(box(0.03, 0.16, 0.03, BRASS).move(0, -0.08, 0))
    m.add(cylinder(0.02, 0.08, WOOD, seg=8).rot_z(90).move(0.0, -0.16, 0.0))
    return m


if __name__ == "__main__":
    out(dough().scale(1.22), "dough")
    out(dough_baked().scale(1.05), "dough-baked")
    out(cherry().scale(1.4), "cherry")
    out(cherry_chopped().scale(1.2), "cherry-chopped")
    out(cream().scale(1.55), "cream")
    out(cream_whipped().scale(1.25), "cream-whipped")
    out(clock_oven(), "clock-oven")
    out(oven_back(), "oven-back")
    out(dial_hand(), "dial-hand")
    out(small_gear(), "small-gear")
    out(whisk_stand(), "whisk-stand")
    out(whisk_arm(), "whisk-arm")
    out(whisk_beater(), "whisk-beater")
    out(crank(), "crank")
