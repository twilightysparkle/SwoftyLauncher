"""Clockwork Works models. Run: python3 models.py (writes the .obj files next to it, textured from atlas.png or fx.png)."""

import math
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, extrude, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
FACE = A.region(0, 0, 256, 256)
BRASS = A.region(256, 0, 384, 128)
BRASS_DARK = A.region(384, 0, 512, 128)
WOOD = A.region(256, 128, 384, 256)
WOOD_LIGHT = A.region(384, 128, 512, 256)
FEATHER = A.region(0, 256, 128, 384)
BELLY = A.region(128, 256, 256, 384)
BEAK = A.region(256, 256, 384, 384)
ROOF = A.region(384, 256, 512, 384)
IRON = A.region(0, 384, 128, 512)
GREEN = A.region(128, 384, 256, 512)
BOB = A.region(256, 384, 384, 512)
EYE = A.region(384, 384, 512, 512)

F = Atlas(256, 256)
GLOW = F.region(0, 0, 128, 128)
MOTE = F.region(128, 0, 256, 128)
LANE = F.region(0, 128, 256, 256)


def out(mesh, name):
    mesh.write(os.path.join(here, name + ".obj"), name)


def ring(r_mid, r_tube, y, region, seg=32, tube=8):
    prof = []
    for k in range(tube + 1):
        a = -math.pi / 2 + 2 * math.pi * k / tube
        prof.append((r_mid + r_tube * math.cos(a), y + r_tube * math.sin(a)))
    return lathe(prof, region, seg)


def facing(m):
    """A part built around +y turned to face -z (towards the camera)."""
    return m.rot_x(-90)


def quad(w, h, region, y=0.0):
    m = Mesh()
    u0, v0, u1, v1 = region
    a = m.vert((-w / 2, y, -h / 2), (u0, v0))
    b = m.vert((w / 2, y, -h / 2), (u1, v0))
    c = m.vert((w / 2, y, h / 2), (u1, v1))
    d = m.vert((-w / 2, y, h / 2), (u0, v1))
    m.flat.update([a, b, c, d])
    m.quad(a, d, c, b)
    return m


def gear(r, teeth, depth, region, side=None, spokes=4, hub=0.18):
    pts = []
    n = teeth * 4
    for i in range(n):
        a = 2 * math.pi * i / n
        rr = r if (i % 4) in (1, 2) else r * 0.86
        pts.append((rr * math.cos(a), rr * math.sin(a)))
    m = Mesh()
    rim = []
    inner = r * 0.72
    for i in range(n):
        a0 = 2 * math.pi * i / n
        a1 = 2 * math.pi * (i + 1) / n
        r0 = r if (i % 4) in (1, 2) else r * 0.86
        r1 = r if ((i + 1) % 4) in (1, 2) else r * 0.86
        seg = extrude([(inner * math.cos(a0), inner * math.sin(a0)), (r0 * math.cos(a0), r0 * math.sin(a0)),
                       (r1 * math.cos(a1), r1 * math.sin(a1)), (inner * math.cos(a1), inner * math.sin(a1))], depth, region, side or region)
        rim.append(seg)
    for s in rim:
        m.add(s)
    for k in range(spokes):
        m.add(box(r * 0.12, inner, depth * 0.8, side or region).move(0, 0, 0).rot_z(360.0 * k / spokes))
    m.add(cylinder(r * hub, depth * 1.4, side or region, seg=16).rot_x(90).move(0, 0, depth * 0.7))
    return m


def clock_face():
    mirrored = (FACE[2], FACE[1], FACE[0], FACE[3])
    m = facing(cylinder(1.0, 0.08, BRASS_DARK, seg=48, cap_region=mirrored))
    m.add(facing(ring(1.0, 0.07, 0.08, BRASS, seg=48, tube=8)))
    m.add(facing(cylinder(0.08, 0.16, BRASS, seg=16)))
    return m


def hand_hour():
    poly = [(-0.05, -0.12), (0.05, -0.12), (0.035, 0.3), (0.09, 0.38), (0.0, 0.52), (-0.09, 0.38), (-0.035, 0.3)]
    return extrude(poly, 0.03, IRON)


def hand_minute():
    poly = [(-0.035, -0.16), (0.035, -0.16), (0.022, 0.6), (0.055, 0.66), (0.0, 0.8), (-0.055, 0.66), (-0.022, 0.6)]
    return extrude(poly, 0.03, IRON)


def big_gear():
    return gear(1.0, 18, 0.1, BRASS, BRASS_DARK, spokes=5)


def pendulum_mount():
    m = box(0.46, 3.75, 0.46, WOOD).move(0, -3.3, 2.3)
    m.add(box(0.58, 0.1, 0.58, BRASS).move(0, 0.45, 2.3))
    m.add(box(0.56, 0.08, 0.56, BRASS).move(0, -1.6, 2.3))
    m.add(sphere(0.12, BRASS, seg=12, rings=8).move(0, 0.55, 2.3))
    m.add(box(0.22, 0.2, 2.55, WOOD).move(0, 0.05, 1.12))
    m.add(box(0.26, 0.05, 2.55, BRASS).move(0, 0.25, 1.12))
    m.add(box(0.12, 0.9, 0.12, BRASS).rot_x(-42).move(0, -0.55, 1.95))
    m.add(gear(0.26, 10, 0.06, BRASS, BRASS_DARK, spokes=4).move(0, 0.0, -0.16))
    m.add(cylinder(0.05, 0.34, IRON, seg=8).rot_x(90).move(0, 0.0, -0.17))
    return m


def pendulum_rod():
    m = cylinder(0.035, 1.0, BRASS, seg=10, caps=False).move(0, -1.0, 0)
    return m


def pendulum_bob():
    m = facing(cylinder(0.36, 0.12, BRASS, seg=36, cap_region=BOB)).move(0, 0, 0.06)
    m.add(facing(ring(0.36, 0.035, 0.12, BRASS_DARK, seg=36, tube=6)).move(0, 0, 0.06))
    back = disc(0.36, 0.0, BOB, seg=36, up=False)
    m.add(facing(back).move(0, 0, 0.06))
    return m


def cuckoo_house():
    m = box(1.0, 0.9, 0.5, WOOD)
    roof_l = box(0.66, 0.06, 0.62, ROOF).rot_z(35).move(-0.26, 1.06, 0)
    roof_r = box(0.66, 0.06, 0.62, ROOF).rot_z(-35).move(0.26, 1.06, 0)
    m.add(roof_l).add(roof_r)
    m.add(extrude([(-0.5, 0.9), (0.5, 0.9), (0.0, 1.25)], 0.48, WOOD).move(0, 0, 0))
    m.add(box(0.5, 0.5, 0.04, IRON).move(0, 0.25, -0.25))
    m.add(box(0.6, 0.06, 0.08, WOOD_LIGHT).move(0, 0.22, -0.27))
    m.add(box(0.6, 0.06, 0.08, WOOD_LIGHT).move(0, 0.77, -0.27))
    for x in (-0.33, 0.33):
        m.add(box(0.06, 0.6, 0.08, WOOD_LIGHT).move(x, 0.2, -0.27))
    for k in range(5):
        a = math.pi * (0.1 + 0.8 * k / 4)
        leaf = extrude([(0.0, 0.0), (0.07, 0.04), (0.14, 0.0), (0.07, -0.04)], 0.03, GREEN).rot_z(math.degrees(a)).move(0.55 * math.cos(a), 1.05 + 0.25 * math.sin(a), -0.26)
        m.add(leaf)
    m.add(sphere(0.06, BRASS, seg=10, rings=6).move(0, 1.2, -0.25))
    return m


def door():
    return box(0.25, 0.5, 0.035, GREEN).move(0.125, 0, 0)


def perch():
    m = box(0.08, 0.04, 0.5, WOOD_LIGHT).move(0, -0.04, 0.0)
    m.add(box(0.2, 0.03, 0.12, WOOD_LIGHT).move(0, -0.05, -0.25))
    return m


def bird_body():
    m = sphere(0.2, FEATHER, seg=20, rings=12).scale(1.0, 0.9, 1.25).move(0, -0.18, 0)
    belly = sphere(0.16, BELLY, seg=16, rings=10).scale(0.95, 0.85, 1.0).move(0, -0.2, -0.08)
    m.add(belly)
    tail = extrude([(-0.08, 0.0), (0.08, 0.0), (0.14, 0.32), (0.0, 0.26), (-0.14, 0.32)], 0.03, FEATHER).rot_x(-78).move(0, -0.06, 0.2)
    m.add(tail)
    return m


def bird_head():
    m = sphere(0.14, FEATHER, seg=18, rings=10)
    for x in (-0.085, 0.085):
        m.add(sphere(0.035, EYE, seg=10, rings=6).move(x, 0.15, -0.09))
    crest = extrude([(-0.04, 0.0), (0.04, 0.0), (0.0, 0.12)], 0.02, FEATHER).rot_x(-20).move(0, 0.26, 0.02)
    m.add(crest)
    return m


def beak_top():
    m = lathe([(0.05, 0.0), (0.035, 0.05), (0.0, 0.13)], BEAK, seg=10).rot_x(-90)
    return m.scale(1.0, 0.7, 1.0)


def beak_bottom():
    m = lathe([(0.04, 0.0), (0.028, 0.04), (0.0, 0.1)], BEAK, seg=10).rot_x(-90)
    return m.scale(1.0, 0.55, 1.0)


def wing():
    poly = [(0.0, 0.0), (0.12, 0.05), (0.3, 0.02), (0.26, -0.06), (0.12, -0.08)]
    return extrude(poly, 0.03, FEATHER).rot_x(90)


def turntable():
    m = cylinder(1.5, 0.04, WOOD_LIGHT, seg=48, cap_region=WOOD)
    m.add(ring(1.5, 0.04, 0.03, BRASS, seg=48, tube=6))
    for k in range(8):
        a = 2 * math.pi * k / 8
        m.add(box(0.05, 0.02, 1.4, BRASS).move(0, 0.04, 0.7).rot_y(math.degrees(a)))
    return m


def hub():
    m = gear(0.3, 12, 0.08, BRASS, BRASS_DARK, spokes=4).rot_x(90)
    m.add(cylinder(0.08, 0.2, BRASS_DARK, seg=12))
    m.add(sphere(0.07, BRASS, seg=10, rings=6).move(0, 0.18, 0))
    return m


def lamp():
    m = box(0.08, 0.06, 0.4, BRASS).move(0, 0.0, 0.2)
    m.add(cylinder(0.12, 0.04, BRASS_DARK, seg=12).move(0, -0.3, 0))
    m.add(cylinder(0.1, 0.24, WOOD_LIGHT, seg=12, caps=False).move(0, -0.26, 0))
    m.add(lathe([(0.14, 0.0), (0.06, 0.1), (0.0, 0.14)], BRASS, seg=12).move(0, -0.04, 0))
    m.add(cylinder(0.02, 0.1, IRON, seg=6).move(0, -0.04, 0.0))
    return m


def bulb():
    return sphere(0.085, GLOW, seg=12, rings=8)


def glow():
    return facing(quad(1.0, 1.0, GLOW))


def mote():
    return facing(quad(1.0, 1.0, MOTE))


def lane():
    return quad(1.0, 1.0, LANE)


def chevron():
    m = Mesh()
    for sign in (1, -1):
        m.add(box(0.62, 0.03, 0.15, ROOF).rot_y(-32 * sign).move(0.0, 0.0, 0.16 * sign))
    return m


def icon_marker():
    return box(0.2, 0.2, 0.2, BRASS)


if __name__ == "__main__":
    out(clock_face(), "clock-face")
    out(hand_hour(), "hand-hour")
    out(hand_minute(), "hand-minute")
    out(big_gear(), "big-gear")
    out(pendulum_mount(), "pendulum-mount")
    out(pendulum_rod(), "pendulum-rod")
    out(pendulum_bob(), "pendulum-bob")
    out(cuckoo_house(), "cuckoo-house")
    out(door(), "door")
    out(perch(), "perch")
    out(bird_body(), "bird-body")
    out(bird_head(), "bird-head")
    out(beak_top(), "beak-top")
    out(beak_bottom(), "beak-bottom")
    out(wing(), "wing")
    out(turntable(), "turntable")
    out(hub(), "hub")
    out(lamp(), "lamp")
    out(bulb(), "bulb")
    out(glow(), "glow")
    out(mote(), "mote")
    out(lane(), "lane")
    out(chevron(), "chevron")
