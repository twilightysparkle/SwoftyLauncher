"""Molten Works models and textures. Run: python3 models.py (writes the .obj files and renders the .svg art to .png with magick)."""

import math
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, extrude, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
BASALT = A.region(0, 0, 128, 128)
CRACK = A.region(128, 0, 256, 128)
IRON = A.region(256, 0, 384, 128)
BRASS = A.region(384, 0, 512, 128)
LEATHER = A.region(0, 128, 128, 256)
WOOD = A.region(128, 128, 256, 256)
SKIN = A.region(256, 128, 384, 256)
BELLY = A.region(384, 128, 512, 256)
EYE = A.region(0, 256, 128, 384)
ROCK = A.region(128, 256, 256, 384)
COAL = A.region(256, 256, 384, 384)
LAVA = A.region(384, 256, 512, 384)
GRATE = A.region(0, 384, 128, 512)
HOT = A.region(128, 384, 256, 512)
STEEL = A.region(256, 384, 384, 512)
SOOT = A.region(384, 384, 512, 512)

F = Atlas(512, 512)
FLAME = F.region(0, 0, 128, 256)
GLOW = F.region(128, 0, 384, 256)
SMOKE = F.region(384, 0, 512, 128)
SPARK = F.region(384, 128, 512, 256)
RING = F.region(256, 256, 384, 384)
FOUNT = F.region(384, 256, 512, 512)

L = Atlas(256, 256)
LAVATILE = L.region(0, 0, 256, 256)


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


def quad_xz(w, d, region, y=0.0, tiles=1.0):
    m = Mesh()
    u0, v0, u1, v1 = region
    du, dv = (u1 - u0) * tiles, (v1 - v0) * tiles
    a = m.vert((-w / 2, y, -d / 2), (u0, v0))
    b = m.vert((w / 2, y, -d / 2), (u0 + du, v0))
    c = m.vert((w / 2, y, d / 2), (u0 + du, v0 + dv))
    e = m.vert((-w / 2, y, d / 2), (u0, v0 + dv))
    m.flat.update([a, b, c, e])
    m.quad(a, e, c, b)
    return m


def torus(r, t, region, seg=16, sides=8):
    prof = [(r + t * math.cos(2 * math.pi * k / sides), t * math.sin(2 * math.pi * k / sides)) for k in range(sides + 1)]
    return lathe(prof, region, seg)


def vent():
    m = Mesh()
    rim = lathe([(0.36, 0.0), (0.5, 0.0), (0.52, 0.03), (0.46, 0.07), (0.36, 0.06)], BASALT, seg=10,
                radius=lambda th, j: 1.0 + 0.07 * math.sin(3 * th + 1.0))
    m.add(rim)
    m.add(disc(0.37, 0.025, HOT, seg=20))
    for i in range(-2, 3):
        m.add(box(0.05, 0.03, 0.62, GRATE).move(i * 0.14, 0.03, 0.0))
    for (a, r) in [(0.3, 0.5), (2.2, 0.53), (4.1, 0.49), (5.3, 0.52)]:
        m.add(sphere(0.06, ROCK, seg=8, rings=5).scale(1.2, 0.6, 1.0).move(r * math.cos(a), 0.0, r * math.sin(a)))
    return m


def vent_pool():
    return disc(0.55, 0.0, LAVA, seg=24).add(lathe([(0.55, 0.0), (0.5, 0.06), (0.0, 0.08)], LAVA, seg=24))


def fountain():
    m = Mesh()
    for rot in (0, 45, 90, 135):
        m.add(quad_xy(0.7, 1.6, FOUNT).rot_y(rot))
    return m


def flame():
    m = Mesh()
    for rot in (0, 60, 120):
        m.add(quad_xy(0.34, 0.56, FLAME).rot_y(rot))
    return m


def billboard(region):
    return quad_xy(1.0, 1.0, region, y0=-0.5)


def lava_tile():
    return quad_xz(1.2, 1.2, LAVATILE)


def crust():
    m = Mesh()
    for (x, z, s, r) in [(-0.3, -0.2, 0.22, 10), (0.25, 0.3, 0.18, 50), (0.1, -0.35, 0.15, 80), (-0.2, 0.35, 0.12, 30)]:
        m.add(cylinder(s, 0.04, SOOT, seg=7, cap_region=SOOT).rot_y(r).move(x, 0.0, z))
    return m


def salamander_body():
    prof = [(0.0, -0.2), (0.05, -0.18), (0.08, -0.1), (0.09, 0.0), (0.085, 0.08), (0.06, 0.15), (0.0, 0.17)]
    m = lathe(prof, SKIN, seg=16).rot_x(90).scale(1.0, 0.7, 1.0)
    belly = lathe([(0.0, -0.17), (0.075, -0.1), (0.08, 0.0), (0.07, 0.1), (0.0, 0.15)], BELLY, seg=12).rot_x(90)
    m.add(belly.scale(0.95, 0.55, 1.0).move(0, -0.012, 0))
    for (x, z) in [(0.0, 0.05), (0.0, -0.08)]:
        m.add(sphere(0.025, HOT, seg=8, rings=5).scale(1.4, 0.5, 1.0).move(x, 0.045, z))
    return m


def salamander_head():
    m = sphere(0.075, SKIN, seg=16, rings=10).scale(1.0, 0.65, 1.35).move(0, -0.05, 0.04)
    m.add(sphere(0.05, BELLY, seg=12, rings=8).scale(1.1, 0.45, 1.3).move(0, -0.07, 0.07))
    for side in (-1, 1):
        m.add(sphere(0.026, EYE, seg=10, rings=6).move(side * 0.052, 0.0, 0.07))
        m.add(sphere(0.012, BELLY, seg=6, rings=4).move(side * 0.06, 0.035, 0.08))
    m.add(lathe([(0.0, 0.0), (0.02, 0.0), (0.0, 0.06)], HOT, seg=6).rot_x(-30).move(0, 0.02, -0.02))
    return m


def salamander_leg():
    m = cylinder(0.022, 0.07, SKIN, seg=8, cap_region=SKIN).move(0, -0.07, 0)
    m.add(sphere(0.026, BELLY, seg=8, rings=5).scale(1.3, 0.5, 1.5).move(0, -0.085, 0.01))
    return m


def salamander_tail(r0, r1, length):
    m = lathe([(r0, 0.0), (r1, length), (0.0, length + 0.01)], SKIN, seg=10).rot_x(-90)
    m.add(sphere(r1 * 0.9, HOT, seg=6, rings=4).scale(1.0, 0.6, 1.0).move(0, r1 * 0.5, -length * 0.5))
    return m


def bellows():
    m = Mesh()
    board = extrude([(-0.16, 0.0), (0.16, 0.0), (0.12, 0.34), (0.03, 0.42), (-0.03, 0.42), (-0.12, 0.34)], 0.03, WOOD)
    m.add(board.rot_x(90).move(0, 0.0, 0.0))
    m.add(cylinder(0.025, 0.18, BRASS, seg=8).rot_x(-90).move(0, 0.0, -0.06))
    return m


def bellows_top():
    board = extrude([(-0.16, 0.0), (0.16, 0.0), (0.12, 0.34), (0.03, 0.42), (-0.03, 0.42), (-0.12, 0.34)], 0.03, WOOD)
    m = board.rot_x(90)
    m.add(cylinder(0.02, 0.16, WOOD, seg=6).move(0, 0.015, 0.42))
    return m


def bellows_bag():
    return lathe([(0.15, 0.0), (0.17, 0.5), (0.15, 1.0)], LEATHER, seg=12).scale(1.0, 1.0, 0.55).rot_x(90).scale(1.0, 1.0, 0.36).move(0, 0, 0.0)


def anvil():
    m = Mesh()
    m.add(box(0.36, 0.22, 0.3, BASALT))
    m.add(box(0.18, 0.14, 0.16, IRON).move(0, 0.22, 0))
    top = extrude([(-0.26, 0.0), (0.18, 0.0), (0.42, 0.06), (0.18, 0.13), (-0.26, 0.13)], 0.18, IRON, STEEL)
    m.add(top.move(0, 0.36, 0))
    m.add(cylinder(0.03, 0.34, WOOD, seg=8).rot_z(70).move(-0.06, 0.52, 0.04))
    m.add(box(0.12, 0.08, 0.08, STEEL).move(-0.2, 0.46, 0.04))
    return m


def pipe(length):
    m = cylinder(0.07, length, BRASS, seg=12, caps=False)
    for y in (0.02, length - 0.06):
        m.add(cylinder(0.085, 0.04, BRASS, seg=12).move(0, y, 0))
    return m


def pipe_elbow():
    m = Mesh()
    seg = 6
    for k in range(seg):
        a0 = math.pi / 2 * k / seg
        c = cylinder(0.07, 0.17, BRASS, seg=12, caps=False).rot_z(-math.degrees(a0)).move(0.25 - 0.25 * math.cos(a0), 0.25 * math.sin(a0), 0)
        m.add(c)
    return m


def gauge():
    m = cylinder(0.11, 0.05, BRASS, seg=16).rot_x(90)
    m.add(disc(0.09, 0.0, STEEL, seg=16).rot_x(-90).move(0, 0, 0.026))
    return m


def needle():
    return box(0.012, 0.08, 0.01, HOT)


def chain_link():
    return torus(0.04, 0.011, IRON, seg=12, sides=6).scale(1.0, 1.0, 1.6).rot_x(90)


def hook():
    m = cylinder(0.015, 0.12, IRON, seg=6)
    m.add(torus(0.05, 0.014, IRON, seg=10, sides=6).rot_x(90).move(0.05, 0.0, 0))
    return m


def crucible():
    m = lathe([(0.0, 0.0), (0.12, 0.0), (0.18, 0.1), (0.2, 0.26), (0.22, 0.3), (0.19, 0.3), (0.17, 0.12), (0.0, 0.06)],
              IRON, seg=16)
    m.add(disc(0.18, 0.26, LAVA, seg=16))
    return m


def hammer_frame():
    m = Mesh()
    for side in (-1, 1):
        m.add(box(0.16, 2.4, 0.16, IRON).move(side * 0.42, 0.0, 0))
    m.add(box(1.04, 0.22, 0.26, IRON).move(0, 2.4, 0))
    m.add(cylinder(0.1, 0.5, BRASS, seg=12).move(0, 2.5, 0))
    m.add(box(0.7, 0.2, 0.5, BASALT))
    m.add(box(0.46, 0.08, 0.36, STEEL).move(0, 0.2, 0))
    return m


def hammer_head():
    m = box(0.5, 0.36, 0.38, IRON)
    m.add(box(0.54, 0.06, 0.42, STEEL).move(0, -0.03, 0))
    m.add(cylinder(0.06, 1.0, STEEL, seg=10).move(0, 0.36, 0))
    return m


def ore_lump():
    return sphere(0.16, ROCK, seg=10, rings=6).scale(1.3, 0.7, 1.0).map(
        lambda p: (p[0] * (1 + 0.12 * math.sin(p[2] * 40)), p[1], p[2] * (1 + 0.1 * math.cos(p[0] * 35))))


def den():
    m = Mesh()
    for (a, r, s) in [(0.0, 0.42, 0.18), (1.1, 0.46, 0.15), (2.3, 0.4, 0.2), (3.4, 0.44, 0.16), (4.5, 0.42, 0.19), (5.5, 0.45, 0.14)]:
        m.add(sphere(s, BASALT, seg=10, rings=6).scale(1.2, 0.8, 1.0).rot_y(math.degrees(a)).move(r * math.cos(a), -0.06, r * math.sin(a)))
    return m


def write_svg(name, text, size=None):
    svg = os.path.join(here, name + ".svg")
    with open(svg, "w") as f:
        f.write(text)
    png = os.path.join(here, name + ".png")
    args = ["magick", "-background", "none", svg]
    if size:
        args += ["-resize", "%dx%d!" % (size, size)]
    subprocess.run(args + [png], check=True)
    print("rendered", png)


GRAIN = """<filter id="grain" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="{f}" numOctaves="4" seed="{s}" stitchTiles="stitch"/>
      <feColorMatrix type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 -1.0 0.6"/><feComposite in2="SourceGraphic" operator="in"/></filter>"""

ATLAS = """<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <defs>
    %s
    <linearGradient id="iron" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#5a5560"/><stop offset="1" stop-color="#25222a"/></linearGradient>
    <linearGradient id="brass" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe59a"/><stop offset="0.45" stop-color="#d9a03a"/><stop offset="1" stop-color="#7c4e12"/></linearGradient>
    <linearGradient id="skin" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff5a1e"/><stop offset="1" stop-color="#c0200c"/></linearGradient>
    <radialGradient id="coal" cx="0.5" cy="0.5" r="0.7"><stop offset="0" stop-color="#fff1a0"/><stop offset="0.4" stop-color="#ff8a1e"/><stop offset="1" stop-color="#7a1606"/></radialGradient>
    <radialGradient id="lava" cx="0.5" cy="0.5" r="0.7"><stop offset="0" stop-color="#fff6b0"/><stop offset="0.45" stop-color="#ffb02a"/><stop offset="1" stop-color="#ff4a0a"/></radialGradient>
    <linearGradient id="hot" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffd34a"/><stop offset="1" stop-color="#ff3a0a"/></linearGradient>
    <linearGradient id="steel" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#b8b6c0"/><stop offset="1" stop-color="#6a6874"/></linearGradient>
  </defs>
  <rect x="0" y="0" width="128" height="128" fill="#2b2830"/>
  <rect x="0" y="0" width="128" height="128" fill="#000" filter="url(#grain)" opacity="0.6"/>
  <rect x="128" y="0" width="128" height="128" fill="#2b2830"/>
  <g stroke="#ff7a1a" stroke-width="4" fill="none"><path d="M140 10 L160 40 L150 70 L176 100 L170 128"/><path d="M220 0 L206 30 L232 60"/><path d="M190 128 L200 100"/></g>
  <rect x="128" y="0" width="128" height="128" fill="#000" filter="url(#grain)" opacity="0.5"/>
  <rect x="256" y="0" width="128" height="128" fill="url(#iron)"/>
  <g fill="#8a8494"><circle cx="270" cy="14" r="4"/><circle cx="370" cy="14" r="4"/><circle cx="270" cy="114" r="4"/><circle cx="370" cy="114" r="4"/></g>
  <rect x="384" y="0" width="128" height="128" fill="url(#brass)"/>
  <path d="M384 22 L512 22" stroke="#fff6c8" stroke-width="6" opacity="0.6"/>
  <rect x="0" y="128" width="128" height="128" fill="#6a3a22"/>
  <g stroke="#3a1e10" stroke-width="5"><path d="M0 150 L128 150 M0 180 L128 180 M0 210 L128 210 M0 240 L128 240"/></g>
  <rect x="128" y="128" width="128" height="128" fill="#7a4a26"/>
  <g stroke="#4a2a14" stroke-width="3"><path d="M128 148 C170 144 210 152 256 146 M128 190 C170 186 210 196 256 188 M128 232 C170 228 210 236 256 230"/></g>
  <rect x="256" y="128" width="128" height="128" fill="url(#skin)"/>
  <g fill="#2a0a06"><circle cx="280" cy="150" r="9"/><circle cx="330" cy="140" r="7"/><circle cx="360" cy="176" r="10"/><circle cx="300" cy="200" r="8"/><circle cx="350" cy="232" r="9"/><circle cx="274" cy="238" r="6"/></g>
  <rect x="384" y="128" width="128" height="128" fill="#ffd24a"/>
  <g fill="#ffb02a"><circle cx="410" cy="160" r="8"/><circle cx="470" cy="210" r="9"/></g>
  <rect x="0" y="256" width="128" height="128" fill="#140c0a"/>
  <circle cx="44" cy="296" r="18" fill="#ffffff"/>
  <rect x="128" y="256" width="128" height="128" fill="#4a3a32"/>
  <g fill="#ffb02a"><circle cx="160" cy="290" r="6"/><circle cx="220" cy="340" r="7"/><circle cx="190" cy="360" r="4"/></g>
  <rect x="128" y="256" width="128" height="128" fill="#000" filter="url(#grain)" opacity="0.4"/>
  <rect x="256" y="256" width="128" height="128" fill="url(#coal)"/>
  <rect x="384" y="256" width="128" height="128" fill="url(#lava)"/>
  <rect x="0" y="384" width="128" height="128" fill="#1e1b22"/>
  <path d="M0 396 L128 396" stroke="#6a6474" stroke-width="6"/>
  <rect x="128" y="384" width="128" height="128" fill="url(#hot)"/>
  <rect x="256" y="384" width="128" height="128" fill="url(#steel)"/>
  <rect x="384" y="384" width="128" height="128" fill="#1a1416"/>
  <rect x="384" y="384" width="128" height="128" fill="#000" filter="url(#grain)" opacity="0.5"/>
</svg>
""" % GRAIN.format(f="0.08", s=3)

FX = """<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <defs>
    <radialGradient id="flame" cx="0.5" cy="0.78" r="0.62" fx="0.5" fy="0.86">
      <stop offset="0" stop-color="#fffbe0"/><stop offset="0.25" stop-color="#ffd25a"/><stop offset="0.6" stop-color="#ff8a1e"/><stop offset="1" stop-color="#d23a0a"/>
    </radialGradient>
    <radialGradient id="glow" cx="0.5" cy="0.5" r="0.5">
      <stop offset="0" stop-color="#ffc66a" stop-opacity="0.8"/><stop offset="0.35" stop-color="#ff8a2a" stop-opacity="0.35"/><stop offset="1" stop-color="#ff5a10" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="smoke" cx="0.5" cy="0.5" r="0.5">
      <stop offset="0" stop-color="#5a5050" stop-opacity="0.75"/><stop offset="0.6" stop-color="#3a3434" stop-opacity="0.35"/><stop offset="1" stop-color="#2a2424" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="spark" cx="0.5" cy="0.5" r="0.5">
      <stop offset="0" stop-color="#ffffe0" stop-opacity="1"/><stop offset="0.3" stop-color="#ffc040" stop-opacity="0.9"/><stop offset="1" stop-color="#ff6010" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="fount" x1="0" y1="1" x2="0" y2="0">
      <stop offset="0" stop-color="#fff3a0" stop-opacity="1"/><stop offset="0.35" stop-color="#ffb02a" stop-opacity="0.95"/><stop offset="0.8" stop-color="#ff4a0a" stop-opacity="0.7"/><stop offset="1" stop-color="#a01a04" stop-opacity="0"/>
    </linearGradient>
  </defs>
  <path d="M64 8 C80 60 112 110 112 170 C112 222 92 250 64 250 C36 250 16 222 16 170 C16 128 40 110 46 70 C52 96 58 104 60 104 C58 70 56 40 64 8 Z" fill="url(#flame)"/>
  <path d="M64 120 C74 150 88 170 88 200 C88 228 78 240 64 240 C50 240 40 228 40 200 C40 176 54 160 64 120 Z" fill="#fff6cf" opacity="0.85"/>
  <rect x="128" y="0" width="256" height="256" fill="url(#glow)"/>
  <circle cx="448" cy="64" r="62" fill="url(#smoke)"/>
  <circle cx="448" cy="192" r="60" fill="url(#spark)"/>
  <circle cx="320" cy="320" r="54" fill="none" stroke="#ffb040" stroke-width="9" opacity="0.9"/>
  <path d="M396 512 C392 440 404 380 420 330 C430 300 440 280 448 262 C456 280 466 300 476 330 C492 380 504 440 500 512 Z" fill="url(#fount)"/>
</svg>
"""

LAVA_SVG = """<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
  <defs>
    <filter id="lava" x="0" y="0" width="100%%" height="100%%">
      <feTurbulence type="fractalNoise" baseFrequency="0.028" numOctaves="4" seed="11" stitchTiles="stitch"/>
      <feColorMatrix type="matrix" values="1 0 0 0 0  1 0 0 0 0  1 0 0 0 0  0 0 0 0 1"/>
      <feComponentTransfer>
        <feFuncR type="table" tableValues="0.18 0.3 0.75 1 1 1"/>
        <feFuncG type="table" tableValues="0.02 0.03 0.12 0.45 0.75 0.95"/>
        <feFuncB type="table" tableValues="0.01 0.01 0.02 0.05 0.2 0.5"/>
        <feFuncA type="table" tableValues="1 1"/>
      </feComponentTransfer>
    </filter>
  </defs>
  <rect width="256" height="256" filter="url(#lava)"/>
</svg>
"""


def texture(name, base, crack, glow, seed, tiles=4):
    rnd = __import__("random").Random(seed)
    cracks = []
    for _ in range(14):
        x, y = rnd.uniform(0, 512), rnd.uniform(0, 512)
        pts = []
        for k in range(5):
            pts.append("%.0f %.0f" % (x, y))
            x += rnd.uniform(-40, 40)
            y += rnd.uniform(-40, 40)
        cracks.append("M" + " L".join(pts))
    tiles_svg = []
    step = 512 // max(1, tiles)
    for i in range(tiles + 1 if tiles else 0):
        tiles_svg.append('<path d="M0 %d L512 %d M%d 0 L%d 512" stroke="#0c0a0e" stroke-width="7" opacity="0.8"/>' % (i * step, i * step, i * step, i * step))
    text = """<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <defs>%s
    <filter id="blur"><feGaussianBlur stdDeviation="4"/></filter></defs>
  <rect width="512" height="512" fill="%s"/>
  <rect width="512" height="512" fill="#000" filter="url(#grain)" opacity="0.55"/>
  %s
  <g fill="none" stroke="%s" stroke-width="10" opacity="0.45" filter="url(#blur)">%s</g>
  <g fill="none" stroke="%s" stroke-width="3" opacity="0.95">%s</g>
</svg>
""" % (GRAIN.format(f="0.05", s=seed), base, "".join(tiles_svg) if tiles else "", glow,
       "".join('<path d="%s"/>' % c for c in cracks), crack, "".join('<path d="%s"/>' % c for c in cracks))
    write_svg(name, text)


BANNER = """<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="256" viewBox="0 0 1024 256">
  <defs><linearGradient id="b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3a1a12"/><stop offset="1" stop-color="#1a0c0a"/></linearGradient></defs>
  <path d="M40 40 L984 40 L1010 128 L984 216 L40 216 L14 128 Z" fill="url(#b)" stroke="#ff8a24" stroke-width="10" stroke-linejoin="round"/>
  <path d="M60 58 L964 58 L986 128 L964 198 L60 198 L38 128 Z" fill="none" stroke="#d9a03a" stroke-width="4" opacity="0.8"/>
</svg>
"""


def icon(body, glow="#ff7a1a"):
    return """<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
  <defs><radialGradient id="g" cx="0.5" cy="0.55" r="0.5"><stop offset="0" stop-color="%s" stop-opacity="0.75"/><stop offset="1" stop-color="%s" stop-opacity="0"/></radialGradient></defs>
  <circle cx="128" cy="134" r="120" fill="url(#g)"/>
  %s
</svg>
""" % (glow, glow, body)


O = "#1c0d08"
VENT_ICON = """<g stroke="%s" stroke-width="10" stroke-linejoin="round">
  <ellipse cx="128" cy="180" rx="100" ry="40" fill="#2b2830"/>
  <ellipse cx="128" cy="176" rx="70" ry="24" fill="#ff8a1e"/>
  <path d="M100 176 C96 120 112 80 128 40 C144 80 160 120 156 176 Z" fill="#ffc23a"/>
  </g>
  <path d="M84 176 L172 176 M92 164 L164 164 M92 188 L164 188" stroke="#1e1b22" stroke-width="7"/>""" % O
CHANNEL_ICON = """<g stroke="%s" stroke-width="10" stroke-linejoin="round">
  <rect x="20" y="40" width="70" height="180" rx="10" fill="#2b2830"/>
  <rect x="166" y="40" width="70" height="180" rx="10" fill="#2b2830"/>
  <rect x="90" y="40" width="76" height="180" fill="#ff7a1a"/>
  </g>
  <g stroke="#ffe27a" stroke-width="6" fill="none"><path d="M106 70 C118 90 138 90 150 70 M106 130 C118 150 138 150 150 130 M106 190 C118 210 138 210 150 190"/></g>""" % O
EMBER_ICON = """<g stroke="%s" stroke-width="9" stroke-linejoin="round" stroke-linecap="round">
  <path d="M40 170 C70 120 120 110 160 120 C190 128 210 150 226 150" fill="none" stroke-width="30"/>
  <path d="M40 170 C70 120 120 110 160 120 C190 128 210 150 226 150" fill="none" stroke="#ff5a1e" stroke-width="16"/>
  <ellipse cx="196" cy="118" rx="38" ry="26" fill="#ff5a1e"/>
  <path d="M80 140 L64 186 M120 124 L118 176 M150 124 L170 168 M170 130 L196 172" stroke-width="12"/>
  </g>
  <g fill="#2a0a06"><circle cx="110" cy="128" r="7"/><circle cx="146" cy="122" r="6"/><circle cx="74" cy="148" r="6"/></g>
  <circle cx="206" cy="108" r="8" fill="#140c0a"/><circle cx="208" cy="105" r="3" fill="#fff"/>""" % O
FOUNDRY_ICON = """<g stroke="%s" stroke-width="10" stroke-linejoin="round">
  <path d="M60 210 L196 210 L180 150 L76 150 Z" fill="#2b2830"/>
  <path d="M40 150 L216 150 L216 126 L168 112 L40 112 Z" fill="#5a5560"/>
  <rect x="96" y="40" width="64" height="58" rx="8" fill="#5a5560"/>
  <path d="M128 98 L128 112" stroke-width="16"/>
  </g>
  <g fill="#ffb02a"><circle cx="70" cy="80" r="7"/><circle cx="190" cy="70" r="6"/><circle cx="200" cy="100" r="4"/></g>""" % O
HOTFOOT_ICON = """<g stroke="%s" stroke-width="10" stroke-linejoin="round">
  <path d="M70 200 C60 150 80 110 100 70 C110 110 130 120 150 100 C170 140 190 170 180 210 Z" fill="#ff8a1e"/>
  <path d="M100 200 C96 170 110 150 120 130 C130 150 150 160 150 200 Z" fill="#ffe27a"/>
  </g>""" % O
WORKS_ICON = """<rect x="8" y="8" width="240" height="240" rx="40" fill="#1a1214"/>
  <circle cx="128" cy="150" r="110" fill="url(#g)"/>
  <g transform="translate(10 60) scale(0.6)">%s</g>
  <g transform="translate(90 20) scale(0.62)">%s</g>""" % (VENT_ICON, EMBER_ICON)


if __name__ == "__main__":
    out(vent(), "vent")
    out(vent_pool(), "vent-pool")
    out(fountain(), "fountain")
    out(flame(), "flame")
    out(billboard(GLOW), "glow")
    out(billboard(SMOKE), "smoke")
    out(billboard(SPARK), "spark")
    out(billboard(RING), "ring")
    out(lava_tile(), "lava-tile")
    out(crust(), "crust")
    out(salamander_body(), "ember-body")
    out(salamander_head(), "ember-head")
    out(salamander_leg(), "ember-leg")
    out(salamander_tail(0.06, 0.045, 0.13), "ember-tail-1")
    out(salamander_tail(0.045, 0.028, 0.13), "ember-tail-2")
    out(salamander_tail(0.028, 0.01, 0.12), "ember-tail-3")
    out(bellows(), "bellows")
    out(bellows_top(), "bellows-top")
    out(bellows_bag(), "bellows-bag")
    out(anvil(), "anvil")
    out(pipe(1.0), "pipe")
    out(pipe_elbow(), "pipe-elbow")
    out(gauge(), "gauge")
    out(needle(), "needle")
    out(chain_link(), "chain-link")
    out(hook(), "hook")
    out(crucible(), "crucible")
    out(hammer_frame(), "hammer-frame")
    out(hammer_head(), "hammer-head")
    out(ore_lump(), "ore")
    out(den(), "den")
    write_svg("atlas", ATLAS)
    write_svg("fx", FX)
    write_svg("lava", LAVA_SVG)
    write_svg("banner", BANNER)
    texture("floor", "#2c2830", "#ff8a24", "#ff5a10", 5, tiles=4)
    texture("wall", "#26222a", "#ff7a1a", "#ff4a0a", 9, tiles=0)
    texture("crystal", "#ff6a14", "#fff0a0", "#ffd060", 13, tiles=0)
    texture("plank", "#3a3438", "#ff9a30", "#ff5a10", 17, tiles=8)
    write_svg("icon", icon(WORKS_ICON))
    write_svg("icon-vent", icon(VENT_ICON))
    write_svg("icon-channel", icon(CHANNEL_ICON))
    write_svg("icon-ember", icon(EMBER_ICON))
    write_svg("icon-foundry", icon(FOUNDRY_ICON))
    write_svg("icon-hot-foot", icon(HOTFOOT_ICON))
