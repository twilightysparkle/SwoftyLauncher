"""Dungeon Works models. Run: python3 models.py (writes the .obj files next to it, textured from atlas.png and fx.png).

atlas.svg and fx.svg are drawn to the regions below; render them with `magick -background none atlas.svg atlas.png`.
"""

import math
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, lathe, sphere  # noqa: E402

A = Atlas(1024, 1024)
IRON = A.region(0, 0, 128, 128)
IRON_HI = A.region(128, 0, 256, 128)
RUST = A.region(256, 0, 384, 128)
STEEL = A.region(384, 0, 512, 128)
WOOD = A.region(512, 0, 768, 128)
WOOD_DARK = A.region(768, 0, 896, 128)
CLOTH = A.region(896, 0, 1024, 128)
STONE = A.region(0, 128, 256, 384)
STONE_DARK = A.region(256, 128, 384, 256)
HOLE = A.region(256, 256, 384, 384)
FUR = A.region(384, 128, 640, 384)
PINK = A.region(640, 128, 768, 256)
EYE = A.region(768, 128, 832, 192)
WHITE = A.region(832, 128, 896, 192)
WHISKER = A.region(896, 128, 1024, 192)
BONE = A.region(768, 192, 896, 256)
SKULL = A.region(640, 256, 768, 384)
WHEEL = A.region(768, 256, 896, 384)
WATER = A.region(896, 192, 1024, 320)
STONE_TOP = A.region(0, 384, 256, 640)
EMBER = A.region(256, 384, 384, 512)

F = Atlas(512, 512)
FLAME = F.region(0, 0, 128, 256)
GLOW = F.region(128, 0, 384, 256)
DUST = F.region(384, 0, 512, 128)
RIPPLE = F.region(384, 128, 512, 256)
WEB = F.region(0, 256, 256, 512)
DROP = F.region(256, 256, 320, 320)


def out(mesh, name):
    mesh.write(os.path.join(here, name + ".obj"), name)


def quad_xy(w, h, region, y0=0.0):
    m = Mesh()
    u0, v0, u1, v1 = region
    a = m.vert((-w / 2, y0, 0), (u0, v0))
    b = m.vert((w / 2, y0, 0), (u1, v0))
    c = m.vert((w / 2, y0 + h, 0), (u1, v1))
    d = m.vert((-w / 2, y0 + h, 0), (u0, v1))
    m.flat.update([a, b, c, d])
    m.quad(a, b, c, d)
    m.quad(a, d, c, b)
    return m


def two_sided(m):
    m.tris.extend([(a, c, b) for a, b, c in list(m.tris)])
    return m


def spike(s, h, region):
    m = Mesh()
    u0, v0, u1, v1 = region
    pts = [(-s, 0, -s), (s, 0, -s), (s, 0, s), (-s, 0, s)]
    tip = (0, -h, 0)
    for i in range(4):
        p, q = pts[i], pts[(i + 1) % 4]
        a = m.vert(p, (u0, v1))
        b = m.vert(q, (u1, v1))
        c = m.vert(tip, ((u0 + u1) / 2, v0))
        m.flat.update([a, b, c])
        m.tri(a, c, b)
    return m


def torus(r, t, region, seg=16, sides=8):
    prof = [(r + t * math.cos(2 * math.pi * k / sides), t * math.sin(2 * math.pi * k / sides)) for k in range(sides + 1)]
    return lathe(prof, region, seg)


def gate_frame():
    m = Mesh()
    for side in (-1, 1):
        x = side * 0.62
        m.add(box(0.24, 1.95, 0.6, STONE).move(x, 0, 0))
        m.add(box(0.3, 0.16, 0.66, STONE_DARK).move(x, 0, 0))
        for y in (0.7, 1.4):
            m.add(box(0.26, 0.07, 0.62, IRON).move(x, y, 0))
        for z in (-0.07, 0.07):
            m.add(box(0.04, 1.95, 0.04, IRON_HI).move(x - side * 0.13, 0.0, z))
    m.add(box(1.48, 0.5, 0.66, STONE, sides={"+y": STONE_TOP}).move(0, 1.95, 0))
    m.add(box(1.56, 0.1, 0.72, STONE_DARK).move(0, 2.43, 0))
    m.add(box(1.16, 0.02, 0.16, HOLE).move(0, 2.53, 0))
    for k in range(7):
        a = math.pi * k / 6
        m.add(box(0.12, 0.1, 0.05, STONE_DARK).move(0.46 * math.cos(a), 1.66 + 0.26 * math.sin(a), -0.33))
    m.add(box(0.08, 0.08, 0.18, IRON).move(0, 2.16, -0.42))
    for side in (-1, 1):
        m.add(cylinder(0.04, 0.12, IRON_HI, seg=10).rot_x(90).move(side * 0.56, 2.2, -0.33))
    return m


def portcullis():
    m = Mesh()
    w, h = 1.06, 1.95
    xs = [-w / 2 + 0.07 + i * (w - 0.14) / 6 for i in range(7)]
    for x in xs:
        m.add(box(0.07, h - 0.16, 0.07, IRON).move(x, 0.16, 0))
        m.add(spike(0.042, 0.16, STEEL).move(x, 0.16, 0))
    for y in (0.36, 0.86, 1.36, h - 0.1):
        m.add(box(w, 0.07, 0.1, IRON_HI).move(0, y, 0))
        for x in xs:
            m.add(sphere(0.022, RUST, seg=6, rings=4).move(x, y + 0.02, -0.055))
    for side in (-1, 1):
        m.add(torus(0.035, 0.012, IRON, seg=10, sides=6).rot_x(90).move(side * 0.42, h + 0.03, 0))
    return m


def chain_link():
    return torus(0.04, 0.011, IRON_HI, seg=12, sides=6).scale(0.65, 1.0, 1.0).rot_x(90).scale(1.0, 1.35, 1.0)


def rat_body():
    prof = [(0.0, 0.0), (0.05, 0.01), (0.09, 0.04), (0.115, 0.09), (0.125, 0.15), (0.12, 0.21), (0.1, 0.27),
            (0.075, 0.31), (0.0, 0.335)]
    m = lathe(prof, FUR, seg=20, radius=lambda th, j: 1.0 + 0.08 * max(0.0, math.cos(th - math.pi * 1.5)))
    m.rot_x(90).move(0, 0, -0.17)
    m.scale(1.0, 0.92, 1.0)
    return m


def rat_head():
    prof = [(0.0, 0.0), (0.075, 0.01), (0.088, 0.05), (0.075, 0.1), (0.045, 0.15), (0.02, 0.18), (0.0, 0.19)]
    m = lathe(prof, FUR, seg=18).rot_x(90)
    m.scale(1.0, 0.9, 1.0)
    m.add(sphere(0.024, PINK, seg=10, rings=6).move(0, -0.024, 0.165))
    for side in (-1, 1):
        m.add(sphere(0.024, EYE, seg=10, rings=6).move(side * 0.045, 0.012, 0.075))
        m.add(sphere(0.008, WHITE, seg=6, rings=4).move(side * 0.05, 0.044, 0.09))
        for k in (-1, 0, 1):
            w = box(0.13, 0.005, 0.005, WHISKER).move(side * 0.07, 0.0, 0.0)
            w.rot_z(side * k * 10).move(side * 0.02, -0.01 + k * 0.006, 0.15)
            m.add(w)
    m.add(box(0.05, 0.012, 0.02, PINK).move(0, -0.05, 0.14))
    return m


def rat_ear():
    m = lathe([(0.0, 0.0), (0.052, 0.0), (0.058, 0.012), (0.045, 0.02), (0.0, 0.01)], PINK, seg=16)
    m.rot_x(-80).scale(1.0, 1.15, 1.0)
    return m


def rat_leg():
    m = cylinder(0.022, 0.1, FUR, seg=8, caps=False).move(0, -0.1, 0)
    m.add(box(0.045, 0.02, 0.07, PINK).move(0, -0.11, 0.015))
    for k in (-1, 0, 1):
        m.add(sphere(0.009, PINK, seg=5, rings=3).move(k * 0.014, -0.11, 0.05))
    return m


def rat_tail(r0, r1, length):
    m = lathe([(r0, 0.0), (r1, length)], PINK, seg=8).rot_x(-90)
    m.add(sphere(r1, PINK, seg=8, rings=4).move(0, -r1, -length))
    return m


def arch_decal(w, h, region, seg=10):
    m = Mesh()
    u0, v0, u1, v1 = region
    r = w / 2
    pts = [(-r, 0.0), (r, 0.0)]
    for k in range(seg + 1):
        a = math.pi * k / seg
        pts.append((r * math.cos(a), h - r + r * math.sin(a)))
    c = m.vert((0, (h - r) * 0.6, 0), ((u0 + u1) / 2, (v0 + v1) / 2))
    idx = [m.vert((x, y, 0), (u0 + (u1 - u0) * (x + r) / w, v0 + (v1 - v0) * y / h)) for x, y in pts]
    m.flat.update(idx + [c])
    ring = [idx[0], idx[1]] + idx[2:]
    order = [idx[0], idx[1]] + idx[2:] + [idx[0]]
    for i in range(len(order) - 1):
        m.tri(c, order[i + 1], order[i])
    return m


def back_bars(y0, y1, posts=True):
    m = Mesh()
    z = 0.36
    if posts:
        for side in (-1, 1):
            m.add(box(0.14, y1 - y0, 0.22, STONE).move(side * 0.53, y0, z))
            m.add(box(0.18, 0.08, 0.26, STONE_DARK).move(side * 0.53, y1 - 0.04, z))
    for i in range(7):
        x = -0.42 + i * 0.14
        m.add(box(0.05, y1 - y0, 0.05, IRON).move(x, y0, z))
    for y in (y0 + 0.02, (y0 + y1) / 2, y1 - 0.08):
        m.add(box(0.96, 0.06, 0.08, IRON_HI).move(0, y, z))
    return m


def rat_hole():
    m = Mesh()
    m.add(box(1.16, 0.95, 0.9, STONE, sides={"+y": STONE_TOP}))
    m.add(box(1.24, 0.14, 0.98, STONE_DARK))
    m.add(box(1.22, 0.1, 0.96, STONE_DARK).move(0, 0.92, 0))
    m.add(two_sided(arch_decal(0.64, 0.56, HOLE)).move(0, 0.0, -0.456))
    for k in range(11):
        a = math.pi * k / 10
        m.add(box(0.1, 0.1, 0.08, STONE_DARK).move(0.37 * math.cos(a), 0.22 + 0.33 * math.sin(a), -0.46))
    for side in (-1, 1):
        m.add(box(0.1, 0.24, 0.08, STONE_DARK).move(side * 0.37, 0.0, -0.46))
    for (x, z, r) in [(0.33, -0.62, 0.03), (-0.3, -0.6, 0.026), (0.12, -0.68, 0.022)]:
        m.add(sphere(r, BONE, seg=6, rings=4).scale(1.0, 0.6, 1.0).move(x, 0.0, z))
    m.add(cylinder(0.016, 0.22, BONE, seg=6).rot_z(86).rot_y(20).move(0.2, 0.02, -0.66))
    for i in range(4):
        x = -0.18 + i * 0.12
        m.add(box(0.04, 0.04, 0.42, RUST).move(x, 1.02, -0.1))
    m.add(box(0.5, 0.04, 0.05, RUST).move(0, 1.02, -0.3))
    m.add(box(0.5, 0.04, 0.05, RUST).move(0, 1.02, 0.1))
    m.add(back_bars(1.02, 2.3))
    return m


def cart_body():
    m = Mesh()
    b, t, y0, y1 = 0.4, 0.5, 0.34, 0.95

    def side(p, q, r, s_, region):
        u0, v0, u1, v1 = region
        a = m.vert(p, (u0, v0))
        bb = m.vert(q, (u1, v0))
        c = m.vert(r, (u1, v1))
        d = m.vert(s_, (u0, v1))
        m.flat.update([a, bb, c, d])
        m.quad(a, bb, c, d)

    lo = [(-b, y0, -b), (b, y0, -b), (b, y0, b), (-b, y0, b)]
    hi = [(-t, y1, -t), (t, y1, -t), (t, y1, t), (-t, y1, t)]
    for i in range(4):
        j = (i + 1) % 4
        side(lo[j], lo[i], hi[i], hi[j], WOOD)
        inner = [(c[0] * 0.88, c[1], c[2] * 0.88) for c in (lo[i], lo[j], hi[j], hi[i])]
        side(inner[0], inner[1], inner[2], inner[3], WOOD_DARK)
        rim_o = [hi[i], hi[j]]
        rim_i = [(c[0] * 0.88, c[1], c[2] * 0.88) for c in (hi[j], hi[i])]
        side(rim_o[0], rim_o[1], rim_i[0], rim_i[1], IRON_HI)
    side((-b, y0, b), (b, y0, b), (b, y0, -b), (-b, y0, -b), WOOD_DARK)
    f = 0.9
    side((-b * f, 0.8, -b * f), (b * f, 0.8, -b * f), (b * f, 0.8, b * f), (-b * f, 0.8, b * f), WOOD_DARK)
    for y in (0.42, 0.62, 0.86):
        k = (y - y0) / (y1 - y0)
        s_ = b + (t - b) * k + 0.012
        for i in range(4):
            m.add(box(2 * s_ + 0.03, 0.06, 0.03, IRON).move(0, y, s_).rot_y(90 * i))
    for cx in (-1, 1):
        for cz in (-1, 1):
            strap = box(0.06, y1 - y0 + 0.02, 0.06, IRON_HI)
            m.add(strap.move(cx * (b + 0.02), y0 - 0.01, cz * (b + 0.02)))
            for y in (0.5, 0.75):
                m.add(sphere(0.022, RUST, seg=6, rings=4).move(cx * (b + (t - b) * (y - y0) / (y1 - y0) + 0.03), y, cz * 0.25))
    for z in (-0.3, 0.3):
        m.add(cylinder(0.03, 1.12, IRON, seg=8).rot_z(90).move(0.56, 0.2, z))
        m.add(box(0.7, 0.1, 0.12, WOOD_DARK).move(0, 0.24, z))
    for z in (-1, 1):
        m.add(box(0.16, 0.14, 0.1, IRON_HI).move(0, 0.26, z * 0.5))
        m.add(torus(0.05, 0.014, IRON, seg=10, sides=6).rot_z(90).move(0, 0.33, z * 0.57))
    return m


def cart_wheel():
    m = cylinder(0.2, 0.07, RUST, seg=20, cap_region=WHEEL).move(0, -0.035, 0).rot_z(90)
    m.add(cylinder(0.22, 0.025, IRON_HI, seg=20).move(0, 0.03, 0).rot_z(90))
    m.add(cylinder(0.055, 0.12, IRON_HI, seg=8).move(0, -0.06, 0).rot_z(90))
    for k in range(8):
        a = 2 * math.pi * k / 8
        cleat = box(0.09, 0.03, 0.05, IRON_HI if k % 2 == 0 else STEEL).move(0, -0.015, 0)
        m.add(cleat.move(0, 0.2, 0).rot_x(math.degrees(a)))
    return m


def rails():
    m = Mesh()
    length = 3.6
    for side in (-1, 1):
        m.add(box(0.05, 0.07, length, STEEL).move(side * 0.32, 0.0, 0))
        m.add(box(0.09, 0.02, length, IRON).move(side * 0.32, 0.0, 0))
    n = 13
    for i in range(n):
        z = -length / 2 + 0.12 + i * (length - 0.24) / (n - 1)
        m.add(box(0.92, 0.035, 0.14, WOOD_DARK).move(0, 0.0, z))
        for side in (-1, 1):
            m.add(box(0.03, 0.03, 0.03, IRON_HI).move(side * 0.4, 0.035, z))
    for end in (-1, 1):
        m.add(box(0.9, 0.22, 0.12, WOOD).move(0, 0.0, end * (length / 2 - 0.06)))
        m.add(box(0.94, 0.06, 0.16, IRON).move(0, 0.2, end * (length / 2 - 0.06)))
        for side in (-1, 1):
            m.add(box(0.1, 0.3, 0.1, WOOD_DARK).move(side * 0.4, 0.0, end * (length / 2 - 0.06)))
    for side in (-1, 1):
        m.add(box(0.18, 0.62, 0.36, STONE, sides={"+y": STONE_TOP}).move(side * 0.62, 0, 0.12))
        m.add(box(0.24, 0.1, 0.42, STONE_DARK).move(side * 0.62, 0, 0.12))
        m.add(box(0.06, 1.68, 0.06, IRON).move(side * 0.62, 0.62, 0.3))
        m.add(sphere(0.05, IRON_HI, seg=8, rings=5).move(side * 0.62, 2.28, 0.3))
    for side in (-1, 1):
        m.add(box(0.12, 0.12, 0.04, RUST).move(side * 0.62, 0.42, -0.07))
    return m


def torch():
    m = Mesh()
    m.add(box(0.16, 0.3, 0.04, IRON).move(0, -0.15, 0))
    m.add(sphere(0.02, IRON_HI, seg=6, rings=4).move(0, 0.1, 0.03))
    m.add(sphere(0.02, IRON_HI, seg=6, rings=4).move(0, -0.1, 0.03))
    arm = box(0.04, 0.04, 0.22, IRON).move(0, -0.02, 0.11)
    m.add(arm)
    cup = lathe([(0.0, 0.0), (0.04, 0.0), (0.07, 0.07), (0.075, 0.1), (0.06, 0.1)], IRON_HI, seg=12).move(0, 0.0, 0.22)
    m.add(cup)
    stick = cylinder(0.032, 0.42, WOOD, seg=10).move(0, -0.06, 0).rot_x(18).move(0, 0.04, 0.22)
    m.add(stick)
    wrap = cylinder(0.046, 0.12, CLOTH, seg=10).rot_x(18).move(0, 0.38, 0.33)
    m.add(wrap)
    m.add(sphere(0.05, EMBER, seg=10, rings=6).scale(1.0, 0.6, 1.0).rot_x(18).move(0, 0.49, 0.37))
    return m


def flame():
    m = Mesh()
    for rot in (0, 60, 120):
        m.add(quad_xy(0.34, 0.56, FLAME).rot_y(rot))
    return m


def glow():
    return quad_xy(1.0, 1.0, GLOW, y0=-0.5)


def cage():
    m = Mesh()
    r, h = 0.3, 0.62
    m.add(torus(r, 0.018, IRON_HI, seg=24, sides=6))
    m.add(torus(r, 0.018, IRON_HI, seg=24, sides=6).move(0, h * 0.55, 0))
    m.add(lathe([(r, h), (r * 0.9, h + 0.14), (r * 0.55, h + 0.24), (0.04, h + 0.28), (0.0, h + 0.29)], IRON, seg=16))
    m.add(disc(r, 0.0, IRON, seg=20, up=True))
    for k in range(12):
        a = 2 * math.pi * k / 12
        m.add(box(0.025, h, 0.025, IRON).move(r * math.cos(a), 0, r * math.sin(a)))
    m.add(torus(0.06, 0.014, IRON_HI, seg=12, sides=6).rot_x(90).move(0, h + 0.33, 0))
    skull = sphere(0.12, SKULL, seg=14, rings=10).scale(1.0, 0.95, 1.1).rot_y(90).move(0.04, 0.03, 0.0)
    skull.add(box(0.12, 0.05, 0.09, BONE).move(0.04, 0.02, 0.06))
    m.add(skull.rot_y(-25))
    m.add(cylinder(0.018, 0.3, BONE, seg=6).rot_z(80).move(0.12, 0.03, -0.12))
    return m


def bars():
    m = Mesh()
    w, h = 2.3, 4.0
    for i in range(7):
        x = -w / 2 + i * w / 6
        m.add(box(0.07, h, 0.07, IRON).move(x, 0, 0))
    for y in (0.05, h * 0.36, h * 0.7, h - 0.07):
        m.add(box(w + 0.1, 0.08, 0.09, IRON_HI).move(0, y, 0))
    return m


def wall_bars():
    m = Mesh()
    m.add(box(1.2, 0.42, 1.0, STONE))
    m.add(box(1.24, 0.12, 1.04, STONE_DARK))
    m.add(box(1.2, 0.2, 0.28, STONE, sides={"+y": STONE_TOP}).move(0, 0.42, -0.36))
    m.add(box(1.2, 0.2, 0.28, STONE, sides={"+y": STONE_TOP}).move(0, 0.42, 0.36))
    m.add(box(1.2, 0.02, 0.44, WATER).move(0, 0.42, 0))
    for z in (-0.23, 0.23):
        m.add(box(1.2, 0.03, 0.04, STONE_DARK).move(0, 0.6, z))
    m.add(back_bars(0.62, 2.3))
    for side in (-1, 1):
        m.add(box(0.12, 0.05, 0.12, RUST).move(side * 0.3, 0.44, 0.0))
    return m


def beam():
    m = Mesh()
    m.add(box(1.2, 0.14, 0.2, WOOD_DARK))
    m.add(box(0.06, 0.16, 0.22, IRON).move(-0.3, -0.01, 0))
    m.add(box(0.06, 0.16, 0.22, IRON).move(0.3, -0.01, 0))
    return m


def weight():
    m = Mesh()
    m.add(box(0.18, 0.24, 0.18, IRON).move(0, -0.26, 0))
    m.add(box(0.22, 0.04, 0.22, IRON_HI).move(0, -0.06, 0))
    m.add(box(0.22, 0.04, 0.22, IRON_HI).move(0, -0.28, 0))
    m.add(torus(0.04, 0.012, IRON_HI, seg=10, sides=6).rot_x(90).move(0, -0.01, 0))
    return m


def eye():
    return quad_xy(0.12, 0.12, GLOW, y0=-0.06)


def lamp():
    m = Mesh()
    m.add(box(0.05, 0.05, 0.2, IRON).move(0, 0.2, 0.1))
    m.add(box(0.18, 0.03, 0.18, IRON_HI).move(0, 0.24, 0.0))
    m.add(lathe([(0.0, 0.27), (0.11, 0.27), (0.05, 0.36), (0.0, 0.37)], IRON, seg=10))
    for k in range(4):
        a = math.pi / 4 + k * math.pi / 2
        m.add(box(0.02, 0.24, 0.02, IRON).move(0.08 * math.cos(a), 0.03, 0.08 * math.sin(a)))
    m.add(box(0.18, 0.03, 0.18, IRON_HI).move(0, 0.0, 0.0))
    m.add(torus(0.03, 0.008, IRON, seg=8, sides=5).rot_x(90).move(0, 0.4, 0))
    return m


def bulb():
    return sphere(0.065, WHITE, seg=10, rings=7).scale(1.0, 1.3, 1.0).move(0, 0.13, 0)


def winch_wheel():
    m = Mesh()
    m.add(torus(0.2, 0.025, WOOD_DARK, seg=20, sides=6).rot_x(90))
    for k in range(6):
        m.add(box(0.03, 0.4, 0.03, WOOD).move(0, -0.2, 0).rot_z(30 * k))
    m.add(cylinder(0.05, 0.08, IRON_HI, seg=10).rot_x(90).move(0, 0, 0.04))
    for k in range(6):
        a = 2 * math.pi * k / 6
        m.add(box(0.03, 0.03, 0.12, IRON).move(0.2 * math.cos(a), 0.2 * math.sin(a), -0.06))
    return m


def drop():
    return sphere(0.04, WATER, seg=8, rings=6).scale(1.0, 1.5, 1.0)


def puddle():
    prof = [(0.0, 0.0), (0.3, 0.0), (0.34, 0.004), (0.36, 0.0)]
    return two_sided(lathe(prof, WATER, seg=24, radius=lambda th, j: 1.0 + 0.12 * math.sin(3 * th) + 0.06 * math.cos(5 * th)))


def ripple():
    m = Mesh()
    u0, v0, u1, v1 = RIPPLE
    a = m.vert((-0.5, 0, -0.5), (u0, v0))
    b = m.vert((0.5, 0, -0.5), (u1, v0))
    c = m.vert((0.5, 0, 0.5), (u1, v1))
    d = m.vert((-0.5, 0, 0.5), (u0, v1))
    m.flat.update([a, b, c, d])
    m.quad(a, d, c, b)
    return two_sided(m)


def web():
    return quad_xy(1.4, 1.4, WEB)


def dust():
    return quad_xy(1.0, 1.0, DUST, y0=-0.5)


if __name__ == "__main__":
    out(gate_frame(), "gate-frame")
    out(portcullis(), "portcullis")
    out(chain_link(), "chain-link")
    out(rat_body(), "rat-body")
    out(rat_head(), "rat-head")
    out(rat_ear(), "rat-ear")
    out(rat_leg(), "rat-leg")
    out(rat_tail(0.026, 0.019, 0.17), "rat-tail-1")
    out(rat_tail(0.019, 0.013, 0.16), "rat-tail-2")
    out(rat_tail(0.013, 0.006, 0.15), "rat-tail-3")
    out(rat_hole(), "rat-hole")
    out(cart_body(), "cart-body")
    out(cart_wheel(), "cart-wheel")
    out(rails(), "rails")
    out(torch(), "torch")
    out(flame(), "flame")
    out(glow(), "glow")
    out(cage(), "cage")
    out(bars(), "bars")
    out(wall_bars(), "wall-bars")
    out(beam(), "beam")
    out(eye(), "eye")
    out(weight(), "weight")
    out(lamp(), "lamp")
    out(bulb(), "bulb")
    out(winch_wheel(), "winch-wheel")
    out(drop(), "drop")
    out(puddle(), "puddle")
    out(ripple(), "ripple")
    out(web(), "web")
    out(dust(), "dust")
