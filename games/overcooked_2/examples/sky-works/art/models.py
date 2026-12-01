"""Sky Works models. Run: python3 models.py (writes the .obj files next to it, all textured from atlas.png).

Render the atlas with `magick -background none atlas.svg atlas.png`. One kitchen cell is 1.2 m; the deck is y=0.
"""

import math
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, extrude, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
BRASS = A.region(0, 0, 128, 128)
WOOD = A.region(128, 0, 256, 128)
DARK = A.region(256, 0, 384, 128)
ROPE = A.region(384, 0, 512, 128)
SKY = A.region(0, 128, 128, 256)
CANVAS = A.region(128, 128, 256, 256)
STRIPE = A.region(256, 128, 384, 256)
RED = A.region(384, 128, 512, 256)
WING = A.region(0, 256, 128, 384)
TAIL = A.region(128, 256, 256, 384)
BEAK = A.region(256, 256, 384, 384)
FACE = A.region(384, 256, 512, 384)
IRON = A.region(0, 384, 128, 512)
BLACK = A.region(128, 384, 256, 512)
GLOW = A.region(256, 384, 384, 512)
GREEN = A.region(384, 384, 512, 512)


def out(mesh, name):
    mesh.write(os.path.join(here, name + ".obj"), name)


def rod(a, b, r, region, seg=8):
    ax, ay, az = a
    bx, by, bz = b
    dx, dy, dz = bx - ax, by - ay, bz - az
    length = math.sqrt(dx * dx + dy * dy + dz * dz)
    m = cylinder(r, length, region, seg=seg, caps=False)
    pitch = math.degrees(math.acos(max(-1.0, min(1.0, dy / length))))
    yaw = math.degrees(math.atan2(dx, dz))
    return m.rot_x(pitch).rot_y(yaw).move(ax, ay, az)


def hatch():
    m = Mesh()
    m.add(box(1.0, 0.012, 1.2, SKY))
    for side in (-1, 1):
        m.add(box(0.12, 0.1, 1.2, DARK).move(side * 0.54, 0, 0))
        m.add(box(0.14, 0.016, 1.2, BRASS).move(side * 0.54, 0.1, 0))
        for z in (-0.5, 0.5):
            m.add(cylinder(0.03, 0.55, BRASS, seg=8).move(side * 0.56, 0.1, z))
            m.add(sphere(0.04, BRASS, seg=8, rings=5).move(side * 0.56, 0.62, z))
        m.add(rod((side * 0.56, 0.5, -0.62), (side * 0.56, 0.47, 0.0), 0.018, ROPE))
        m.add(rod((side * 0.56, 0.47, 0.0), (side * 0.56, 0.5, 0.62), 0.018, ROPE))
    return m


def gangplank():
    m = Mesh()
    for k in range(5):
        z = -0.36 + 0.18 * k
        m.add(box(1.52, 0.05, 0.16, WOOD).move(0, 0.02, z))
    for x in (-0.45, 0.0, 0.45):
        m.add(box(0.08, 0.03, 0.86, DARK).move(x, 0.0, 0))
    for side in (-1, 1):
        for x in (-0.62, 0.62):
            m.add(cylinder(0.03, 0.55, DARK, seg=8).move(x, 0.05, side * 0.47))
        m.add(rod((-0.62, 0.5, side * 0.47), (0.0, 0.44, side * 0.47), 0.02, ROPE))
        m.add(rod((0.0, 0.44, side * 0.47), (0.62, 0.5, side * 0.47), 0.02, ROPE))
    return m


def crane_mast():
    m = Mesh()
    m.add(box(0.74, 0.22, 0.74, DARK))
    m.add(box(0.8, 0.03, 0.8, BRASS).move(0, 0.22, 0))
    m.add(cylinder(0.11, 2.3, WOOD, seg=12).move(0, 0.24, 0))
    for y in (0.5, 1.2, 1.9, 2.45):
        m.add(cylinder(0.125, 0.06, BRASS, seg=12).move(0, y, 0))
    for side in (-1, 1):
        m.add(box(0.06, 0.4, 0.3, DARK).move(side * 0.22, 0.24, -0.25))
    m.add(sphere(0.12, BRASS, seg=10, rings=6).move(0, 2.5, 0))
    return m


def crane_drum():
    m = cylinder(0.12, 0.36, ROPE, seg=14, caps=True, cap_region=DARK).rot_z(90).move(0.18, 0, 0)
    m.add(cylinder(0.02, 0.18, IRON, seg=6).rot_z(90).move(0.36, 0, 0))
    m.add(box(0.03, 0.2, 0.04, IRON).move(0.37, -0.02, 0))
    m.add(cylinder(0.025, 0.12, WOOD, seg=6).rot_z(90).move(0.5, 0.17, 0))
    return m


def crane_boom():
    m = Mesh()
    m.add(box(1.5, 0.12, 0.14, WOOD).move(0.62, -0.06, 0))
    m.add(box(0.2, 0.2, 0.2, BRASS).move(0, -0.1, 0))
    m.add(cylinder(0.09, 0.05, BRASS, seg=12).rot_x(90).move(1.3, -0.12, -0.025))
    m.add(rod((-0.2, -0.02, 0.0), (1.3, -0.04, 0.0), 0.012, ROPE))
    m.add(rod((0.0, 0.4, 0.0), (1.2, -0.02, 0.0), 0.014, ROPE))
    m.add(rod((0.0, 0.4, 0.0), (-0.4, -0.05, 0.0), 0.014, ROPE))
    m.add(box(0.2, 0.22, 0.24, IRON).move(-0.42, -0.2, 0))
    return m


def rope_unit():
    return cylinder(0.018, 1.0, ROPE, seg=6, caps=False)


def bridle():
    m = Mesh()
    top = (0.0, 0.95, 0.0)
    for x in (-0.5, 0.5):
        for z in (-0.5, 0.5):
            m.add(rod((x, 0.0, z), top, 0.014, ROPE, seg=5))
            m.add(sphere(0.03, BRASS, seg=6, rings=4).move(x, -0.02, z))
    m.add(lathe([(0.07, 0.93), (0.09, 0.95), (0.07, 0.97), (0.05, 0.95), (0.07, 0.93)], BRASS, seg=12))
    m.add(lathe([(0.0, 0.88), (0.04, 0.92), (0.0, 0.96)], IRON, seg=8))
    return m


def vane_pole():
    m = Mesh()
    m.add(cylinder(0.2, 0.08, DARK, seg=12))
    m.add(cylinder(0.04, 1.9, BRASS, seg=10).move(0, 0.08, 0))
    m.add(sphere(0.07, BRASS, seg=10, rings=6).move(0, 1.9, 0))
    for (dx, dz, letter) in ((1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0)):
        m.add(rod((0, 1.55, 0), (dx * 0.28, 1.55, dz * 0.28), 0.012, BRASS, seg=5))
        m.add(sphere(0.035, BRASS, seg=6, rings=4).move(dx * 0.28, 1.52, dz * 0.28))
    return m


def vane_arrow():
    m = Mesh()
    m.add(box(0.9, 0.03, 0.03, IRON).move(0, -0.015, 0))
    head = extrude([(0.45, 0.0), (0.3, 0.1), (0.3, -0.1)], 0.02, BRASS).rot_x(90)
    m.add(head)
    tail = extrude([(-0.45, 0.14), (-0.22, 0.0), (-0.45, -0.14), (-0.38, 0.0)], 0.02, STRIPE).rot_x(90)
    m.add(tail)
    return m


def vane_cups():
    m = Mesh()
    for k in range(4):
        a = math.radians(90 * k)
        x, z = 0.26 * math.cos(a), 0.26 * math.sin(a)
        m.add(rod((0, 0, 0), (x, 0, z), 0.01, IRON, seg=5))
        m.add(lathe([(0.0, -0.05), (0.05, -0.04), (0.06, 0.0), (0.0, 0.0)], BRASS, seg=10).rot_z(90).rot_y(-math.degrees(a) + 90).move(x, 0, z))
    return m


def sail_mast():
    m = Mesh()
    m.add(cylinder(0.16, 0.2, DARK, seg=10))
    m.add(cylinder(0.08, 3.4, WOOD, seg=10).move(0, 0.2, 0))
    for y in (1.0, 2.0, 3.0):
        m.add(cylinder(0.09, 0.05, BRASS, seg=10).move(0, y, 0))
    m.add(cylinder(0.05, 2.2, WOOD, seg=8).rot_z(90).move(1.1, 3.2, 0.1))
    m.add(cylinder(0.045, 2.0, WOOD, seg=8).rot_z(90).move(1.0, 1.15, 0.1))
    m.add(box(0.36, 0.3, 0.36, DARK).move(0, 3.45, 0))
    m.add(cylinder(0.2, 0.04, BRASS, seg=12).move(0, 3.75, 0))
    return m


def perch():
    m = Mesh()
    m.add(cylinder(0.22, 0.1, DARK, seg=12))
    m.add(cylinder(0.05, 1.25, DARK, seg=8).move(0, 0.1, 0))
    m.add(cylinder(0.035, 0.6, WOOD, seg=8).rot_z(90).move(0.3, 1.3, 0))
    for side in (-1, 1):
        m.add(sphere(0.045, BRASS, seg=8, rings=5).move(side * 0.3, 1.28, 0))
    m.add(lathe([(0.0, 0.0), (0.07, 0.0), (0.09, 0.07), (0.08, 0.075)], BRASS, seg=10).move(0.22, 1.36, 0))
    m.add(cylinder(0.07, 0.02, BRASS, seg=10).move(0, 0.75, 0))
    return m


def parrot_body():
    m = sphere(0.1, RED, seg=14, rings=9).move(0, -0.1, 0).scale(0.85, 1.25, 0.95).rot_x(-18)
    m.add(sphere(0.06, RED, seg=10, rings=6).move(0, -0.06, 0).scale(1.0, 1.2, 1.0).move(0, 0.1, 0.03))
    return m


def parrot_head():
    m = sphere(0.075, RED, seg=14, rings=9).move(0, -0.075, 0)
    for side in (-1, 1):
        m.add(sphere(0.05, FACE, seg=10, rings=6).move(0, -0.05, 0).scale(0.4, 0.9, 1.0).move(side * 0.052, 0.0, 0.025))
        m.add(sphere(0.016, BLACK, seg=8, rings=5).move(0, -0.016, 0).move(side * 0.066, 0.015, 0.03))
    beak = lathe([(0.0, 0.0), (0.035, 0.0), (0.03, 0.035), (0.016, 0.06), (0.0, 0.075)], BEAK, seg=10)
    m.add(beak.rot_x(115).move(0, 0.0, 0.065))
    hat = extrude([(-0.13, 0.0), (-0.07, 0.03), (0.0, 0.085), (0.07, 0.03), (0.13, 0.0), (0.0, 0.02)], 0.09, BLACK)
    m.add(hat.move(0, 0.06, -0.005))
    m.add(box(0.2, 0.018, 0.092, BRASS).move(0, 0.06, -0.005))
    return m


def parrot_wing():
    w = extrude([(0.0, 0.03), (0.08, 0.06), (0.24, 0.02), (0.36, -0.04), (0.22, -0.03), (0.1, -0.05), (0.0, -0.03)], 0.022, WING)
    return w.rot_x(90).rot_y(-90).rot_x(-10)


def parrot_tail():
    m = Mesh()
    for k, (dx, ln) in enumerate([(-0.03, 0.3), (0.0, 0.36), (0.03, 0.3)]):
        f = extrude([(0.0, 0.025), (ln, 0.012), (ln + 0.04, 0.0), (ln, -0.012), (0.0, -0.025)], 0.014, TAIL)
        m.add(f.rot_x(90).rot_y(90).move(dx, 0.0, 0.0).rot_x(-25))
    return m


def parrot_foot():
    m = cylinder(0.012, 0.07, IRON, seg=6).move(0, -0.07, 0)
    for a in (-30, 0, 30):
        m.add(box(0.012, 0.012, 0.05, IRON).rot_y(a).move(0, -0.075, 0.02))
    return m


def cloud():
    m = Mesh()
    for (x, y, z, r) in [(0, 0, 0, 1.0), (0.9, -0.15, 0.2, 0.75), (-0.9, -0.2, -0.1, 0.8), (0.4, 0.35, -0.3, 0.7),
                         (-0.4, 0.3, 0.35, 0.65), (1.6, -0.3, -0.1, 0.5), (-1.6, -0.35, 0.1, 0.5)]:
        m.add(sphere(r, CANVAS, seg=12, rings=8).move(x, y - r, z))
    return m.scale(1.0, 0.6, 0.8)


def lantern():
    m = Mesh()
    m.add(cylinder(0.11, 0.04, BRASS, seg=10))
    m.add(cylinder(0.08, 0.05, BRASS, seg=10).move(0, 0.3, 0))
    m.add(lathe([(0.11, 0.33), (0.06, 0.4), (0.0, 0.42)], BRASS, seg=10))
    for k in range(4):
        a = math.radians(45 + 90 * k)
        m.add(cylinder(0.012, 0.28, BRASS, seg=5).move(0.1 * math.cos(a), 0.03, 0.1 * math.sin(a)))
    m.add(lathe([(0.015, 0.42), (0.03, 0.46), (0.015, 0.5), (0.0, 0.46)], IRON, seg=8))
    return m


def lantern_glass():
    return cylinder(0.085, 0.26, GLOW, seg=10).move(0, 0.04, 0)


def barrel():
    prof = [(0.22, 0.0), (0.26, 0.15), (0.27, 0.3), (0.26, 0.45), (0.22, 0.6)]
    m = lathe(prof, WOOD, seg=16)
    m.add(disc(0.22, 0.6, DARK, seg=16))
    for y in (0.08, 0.5):
        m.add(lathe([(0.265, y), (0.275, y + 0.03), (0.265, y + 0.06)], IRON, seg=16))
    return m


def rope_coil():
    m = Mesh()
    for k in range(3):
        r = 0.22 - 0.04 * k
        prof = [(r + 0.035 * math.cos(2 * math.pi * i / 6), 0.035 + 0.035 * math.sin(2 * math.pi * i / 6) + 0.06 * k) for i in range(7)]
        m.add(lathe(prof, ROPE, seg=16))
    return m


def crate_box():
    m = box(0.5, 0.42, 0.5, WOOD, sides={"+y": DARK})
    for x in (-0.24, 0.24):
        m.add(box(0.04, 0.44, 0.52, DARK).move(x, 0, 0))
    return m


def streak():
    m = Mesh()
    a = m.vert((-0.02, 0.0, -0.6), (0.6, 0.85))
    b = m.vert((0.02, 0.0, -0.6), (0.61, 0.85))
    c = m.vert((0.02, 0.0, 0.6), (0.61, 0.86))
    d = m.vert((-0.02, 0.0, 0.6), (0.6, 0.86))
    e = m.vert((0.0, 0.02, -0.6), (0.6, 0.85))
    f = m.vert((0.0, -0.02, -0.6), (0.61, 0.85))
    g = m.vert((0.0, -0.02, 0.6), (0.61, 0.86))
    h = m.vert((0.0, 0.02, 0.6), (0.6, 0.86))
    for q in ((a, b, c, d), (d, c, b, a), (e, f, g, h), (h, g, f, e)):
        m.quad(*q)
    m.flat.update(range(8))
    return m


def scorch():
    m = disc(0.36, 0.0, GLOW, seg=14)
    pts = []
    return m


def pallet():
    m = Mesh()
    for k in range(5):
        x = -0.4 + 0.2 * k
        m.add(box(0.17, 0.05, 1.0, WOOD).move(x, 0.0, 0))
    for z in (-0.42, 0.42):
        m.add(box(1.04, 0.07, 0.1, DARK).move(0, -0.07, z))
    for x in (-0.5, 0.5):
        for z in (-0.5, 0.5):
            m.add(sphere(0.035, BRASS, seg=6, rings=4).move(x, -0.02, z))
    return m


def wisp():
    return sphere(0.2, CANVAS, seg=10, rings=6).move(0, -0.2, 0).scale(1.0, 0.08, 0.6)


def cargo_stack():
    m = Mesh()
    m.add(barrel().move(-0.25, 0, 0.2))
    m.add(barrel().scale(0.85).move(0.28, 0, 0.25))
    m.add(crate_box().move(0.1, 0, -0.25))
    m.add(crate_box().scale(0.8).rot_y(20).move(0.1, 0.44, -0.25))
    m.add(rope_coil().move(-0.3, 0.6, 0.2))
    return m


if __name__ == "__main__":
    for fn, name in [(hatch, "hatch"), (gangplank, "gangplank"), (crane_mast, "crane-mast"), (crane_drum, "crane-drum"),
                     (crane_boom, "crane-boom"), (rope_unit, "rope"), (bridle, "bridle"), (vane_pole, "vane-pole"),
                     (vane_arrow, "vane-arrow"), (vane_cups, "vane-cups"), (sail_mast, "sail-mast"), (perch, "perch"),
                     (parrot_body, "parrot-body"), (parrot_head, "parrot-head"), (parrot_wing, "parrot-wing"),
                     (parrot_tail, "parrot-tail"), (parrot_foot, "parrot-foot"), (cloud, "cloud"), (lantern, "lantern"),
                     (lantern_glass, "lantern-glass"), (barrel, "barrel"), (rope_coil, "rope-coil"), (crate_box, "cargo-box"), (streak, "streak"), (scorch, "scorch"),
                     (pallet, "pallet"), (wisp, "wisp"), (cargo_stack, "cargo-stack")]:
        out(fn(), name)
