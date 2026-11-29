"""Dungeon Larder instruction pictures. Run: python3 howto.py [preview_dir]

Writes howto-gruel/stew/gates/rat .svg and .png next to it: 1325x804, transparent, drawn
only inside x 40-1285, y 165-655 (the game draws its own blackboard, title, caption and
page counter around them). The chalk look comes from SVG filters: a low-frequency
turbulence displaces every edge, a fine noise masks alpha so fills and strokes look
powdery, and a dilated silhouette ring gives each object its off-white chalk outline.
With a preview_dir it also writes each picture composited on a dark board for checking.
"""

import math
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
W, H = 1325, 804
BOX = (40, 165, 1285, 655)
HATCH = 35

INK = "#18171c"
CHALK = "#ece8dd"
TEAL = "#69d6c5"
TEAL_LIGHT = "#a8f0e3"
SPOT = "#dcfaf2"
STEM = "#efe6cf"
TURNIP_TOP = "#b67fc4"
TURNIP_BOTTOM = "#efe8d8"
LEAF = ("#8cc65a", "#a2d46e", "#95cd63")
POT = "#8d96a9"
POT_RIM = "#646b7e"
STONE = "#a5aab8"
STONE_LIGHT = "#c2c6d1"
HOLE = "#232128"
IRON = "#aeacbd"
WOOD = "#cc9c68"
WOOD_DARK = "#9c6e47"
FLAME = "#f0a35e"
FLAME_IN = "#f6d77e"
PLATE = "#e7dfc7"
PLATE_RIM = "#cfc5a8"
BOWL = "#a698c4"
BOWL_RIM = "#8b7cae"
GRUEL = "#74dccb"
STEW = "#c99a62"
CREAM = "#efe6cc"
ELAPSED = "#f2c27e"
LAMP_GREEN = "#93e38a"
LAMP_RED = "#f27d6e"
YELLOW = "#f4d572"
RAT = "#a8a7b5"
RAT_HEAD = "#b5b4c2"
RAT_BELLY = "#d2d1dc"
PINK = "#eea3b4"
PEACH = "#f2c6a3"
HAIR = "#9b6a45"
HAT = "#e6edf1"
JACKET = "#bdd7e3"
SCARF = "#86c46e"
STEAM = "#dbe6ea"


def fmt(v):
    return f"{v:.1f}".rstrip("0").rstrip(".")


def path(d, fill, sw=9, stroke=INK, extra=""):
    return (f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{fmt(sw)}" '
            f'stroke-linejoin="round" stroke-linecap="round" {extra}/>')


def line(d, color=INK, sw=9, extra=""):
    return (f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{fmt(sw)}" '
            f'stroke-linejoin="round" stroke-linecap="round" {extra}/>')


def circle(cx, cy, r, fill, sw=9, stroke=INK):
    return f'<circle cx="{fmt(cx)}" cy="{fmt(cy)}" r="{fmt(r)}" fill="{fill}" stroke="{stroke}" stroke-width="{fmt(sw)}"/>'


def ellipse(cx, cy, rx, ry, fill, sw=9, stroke=INK, rot=0):
    t = f' transform="rotate({fmt(rot)} {fmt(cx)} {fmt(cy)})"' if rot else ""
    return (f'<ellipse cx="{fmt(cx)}" cy="{fmt(cy)}" rx="{fmt(rx)}" ry="{fmt(ry)}" fill="{fill}" '
            f'stroke="{stroke}" stroke-width="{fmt(sw)}"{t}/>')


def tube(d, color, sw):
    return line(d, INK, sw + 9) + line(d, color, sw)


def at(content, x, y, s=1.0, r=0.0, flip=False):
    sx = -s if flip else s
    return f'<g transform="translate({fmt(x)} {fmt(y)}) rotate({fmt(r)}) scale({fmt(sx)} {fmt(s)})">{content}</g>'


class Obj:
    def __init__(self, glow="", under="", body="", chalk=""):
        self.layers = {"glow": glow, "under": under, "body": body, "chalk": chalk}

    def at(self, x, y, s=1.0, r=0.0, flip=False):
        return Obj(**{k: at(v, x, y, s, r, flip) if v else "" for k, v in self.layers.items()})


class Picture:
    def __init__(self, name, seed):
        self.name = name
        self.seed = seed
        self.layers = {"glow": [], "under": [], "body": [], "chalk": []}

    def add(self, obj):
        for k, v in obj.layers.items():
            if v:
                self.layers[k].append(v)

    def svg(self):
        s = self.seed
        cx, cy = (BOX[0] + BOX[2]) / 2, (BOX[1] + BOX[3]) / 2
        bw, bh = BOX[2] - BOX[0], BOX[3] - BOX[1]
        t = math.radians(HATCH)
        hw = bw / 2 * math.cos(t) + bh / 2 * math.sin(t) + 30
        hh = bw / 2 * math.sin(t) + bh / 2 * math.cos(t) + 30
        region = (f'filterUnits="userSpaceOnUse" x="{fmt(cx - hw)}" y="{fmt(cy - hh)}" width="{fmt(2 * hw)}" '
                  f'height="{fmt(2 * hh)}" color-interpolation-filters="sRGB"')
        grads = "".join(
            f'<radialGradient id="glow-{n}"><stop offset="0" stop-color="{c}" stop-opacity="{o}"/>'
            f'<stop offset="1" stop-color="{c}" stop-opacity="0"/></radialGradient>'
            for n, c, o in (("teal", TEAL, 0.4), ("green", LAMP_GREEN, 0.5), ("red", LAMP_RED, 0.5),
                            ("yellow", YELLOW, 0.4), ("fire", FLAME, 0.35)))

        def grain(seed, fine, a, b, c):
            return (f'<feTurbulence type="fractalNoise" baseFrequency="{fine}" numOctaves="3" seed="{seed}"/>'
                    f'<feColorMatrix type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  1 0 0 0 0" result="fineA"/>'
                    f'<feTurbulence type="fractalNoise" baseFrequency="0.02" numOctaves="2" seed="{seed + 1}"/>'
                    f'<feColorMatrix type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  1 0 0 0 0" result="coarseA"/>'
                    f'<feComposite in="fineA" in2="coarseA" operator="arithmetic" k1="0" k2="{a}" k3="{b}" k4="{c}" result="grain"/>')

        defs = f"""<defs>
  {grads}
  <clipPath id="box"><rect x="{BOX[0]}" y="{BOX[1]}" width="{bw}" height="{bh}"/></clipPath>
  <filter id="sticker" {region}>
    <feTurbulence type="fractalNoise" baseFrequency="0.022" numOctaves="2" seed="{s}" result="warp"/>
    <feDisplacementMap in="SourceGraphic" in2="warp" scale="7" xChannelSelector="R" yChannelSelector="G" result="wob"/>
    <feMorphology in="SourceAlpha" operator="dilate" radius="5.5" result="fat"/>
    <feTurbulence type="fractalNoise" baseFrequency="0.035" numOctaves="2" seed="{s + 1}" result="warp2"/>
    <feDisplacementMap in="fat" in2="warp2" scale="9" xChannelSelector="R" yChannelSelector="G" result="fatw"/>
    <feComposite in="fatw" in2="wob" operator="out" result="ring"/>
    <feFlood flood-color="{CHALK}"/>
    <feComposite in2="ring" operator="in" result="halo"/>
    {grain(s + 2, "0.16 0.6", 3.4, 1.8, -1.5)}
    <feComposite in="halo" in2="grain" operator="in" result="haloG"/>
    <feTurbulence type="fractalNoise" baseFrequency="0.011 0.21" numOctaves="2" seed="{s + 4}"/>
    <feColorMatrix type="matrix" values="0 0 0 0 1  0 0 0 0 0.99  0 0 0 0 0.95  2.2 0 0 0 -1.25" result="streak"/>
    <feComposite in="streak" in2="wob" operator="in" result="streakIn"/>
    <feMerge result="lit"><feMergeNode in="wob"/><feMergeNode in="streakIn"/></feMerge>
    {grain(s + 5, "0.2 0.65", 3.0, 1.5, -1.1).replace('result="grain"', 'result="bgrain"')}
    <feComposite in="lit" in2="bgrain" operator="in" result="bodyG"/>
    <feMerge><feMergeNode in="haloG"/><feMergeNode in="bodyG"/></feMerge>
  </filter>
  <filter id="chalk" {region}>
    <feTurbulence type="fractalNoise" baseFrequency="0.03" numOctaves="2" seed="{s + 7}" result="warp"/>
    <feDisplacementMap in="SourceGraphic" in2="warp" scale="6" xChannelSelector="R" yChannelSelector="G" result="wob"/>
    {grain(s + 8, "0.16 0.6", 3.4, 1.8, -1.55)}
    <feComposite in="wob" in2="grain" operator="in"/>
  </filter>
  <filter id="smudge" {region}>
    {grain(s + 10, "0.3 0.6", 2.4, 1.2, -1.3)}
    <feComposite in="SourceGraphic" in2="grain" operator="in"/>
  </filter>
</defs>"""

        def layer(name, filt):
            content = "".join(self.layers[name])
            return (f'<g transform="rotate({-HATCH} {fmt(cx)} {fmt(cy)})" filter="url(#{filt})">'
                    f'<g transform="rotate({HATCH} {fmt(cx)} {fmt(cy)})">{content}</g></g>')

        body = (f'<g clip-path="url(#box)">' + layer("glow", "smudge") + layer("under", "chalk")
                + layer("body", "sticker") + layer("chalk", "chalk") + '</g>')
        return f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">\n{defs}\n{body}\n</svg>\n'


def arrow(x1, y1, x2, y2, bend=0.0, color=CHALK, sw=8, head=28, dashed=False):
    mx, my = (x1 + x2) / 2, (y1 + y2) / 2
    dx, dy = x2 - x1, y2 - y1
    n = math.hypot(dx, dy)
    cx, cy = mx - dy / n * bend, my + dx / n * bend
    tx, ty = x2 - cx, y2 - cy
    tn = math.hypot(tx, ty)
    tx, ty = tx / tn, ty / tn
    pts = []
    for sgn in (1, -1):
        a = math.radians(152 * sgn)
        hx = tx * math.cos(a) - ty * math.sin(a)
        hy = tx * math.sin(a) + ty * math.cos(a)
        pts.append((x2 + hx * head, y2 + hy * head))
    dash = ' stroke-dasharray="18 16"' if dashed else ""
    shaft = line(f"M{fmt(x1)} {fmt(y1)} Q{fmt(cx)} {fmt(cy)} {fmt(x2)} {fmt(y2)}", color, sw, dash)
    tip = line(f"M{fmt(pts[0][0])} {fmt(pts[0][1])} L{fmt(x2)} {fmt(y2)} L{fmt(pts[1][0])} {fmt(pts[1][1])}", color, sw)
    return Obj(chalk=shaft + tip)


def burst(cx, cy, rx, ry, n=12, start=0.0, skip=(), length=30, width=11, color=CHALK):
    out = []
    for i in range(n):
        a = start + 360 * i / n
        if any(abs((a - s + 180) % 360 - 180) < 14 for s in skip):
            continue
        t = math.radians(a)
        ux, uy = math.cos(t), math.sin(t)
        L = length if i % 2 == 0 else length * 0.72
        bx, by = cx + rx * ux, cy + ry * uy
        ox, oy = bx + ux * L, by + uy * L
        px, py = -uy * width / 2, ux * width / 2
        out.append(path(f"M{fmt(bx)} {fmt(by)} L{fmt(ox + px)} {fmt(oy + py)} L{fmt(ox - px)} {fmt(oy - py)} Z",
                        color, 3, color))
    return Obj(chalk="".join(out))


def rays(cx, cy, r0, r1, angles, color, sw=6):
    out = []
    for a in angles:
        t = math.radians(a)
        out.append(line(f"M{fmt(cx + r0 * math.cos(t))} {fmt(cy + r0 * math.sin(t))} "
                        f"L{fmt(cx + r1 * math.cos(t))} {fmt(cy + r1 * math.sin(t))}", color, sw))
    return "".join(out)


GLYPHS = {
    "4": (44, ["M28 56 L28 2 L3 38 L41 38"], []),
    "0": (44, ["M21 2 C7 2 3 18 3 29 C3 42 8 56 21 56 C34 56 39 42 39 29 C39 18 35 2 21 2 Z"], []),
    "s": (38, ["M33 26 C28 19 9 18 8 29 C7 38 33 37 33 47 C33 57 12 58 5 51"], []),
    "S": (42, ["M36 10 C31 1 6 -1 5 14 C4 28 37 26 37 42 C37 57 10 59 3 48"], []),
    "H": (44, ["M5 2 L5 56 M37 2 L37 56 M5 29 L37 29"], []),
    "O": (46, ["M22 2 C8 2 3 16 3 29 C3 44 9 56 22 56 C35 56 41 44 41 29 C41 16 36 2 22 2 Z"], []),
    "!": (22, ["M11 2 L11 38"], [(11, 52)]),
}


def letters(text, x, y, h, color, sw):
    k = h / 56
    total = sum(GLYPHS[c][0] for c in text) * k
    cx = x - total / 2
    out = []
    for c in text:
        adv, strokes, dots = GLYPHS[c]
        g = "".join(line(d, color, sw / k) for d in strokes)
        g += "".join(circle(dx, dy, sw / k * 0.62, color, 0, color) for dx, dy in dots)
        out.append(at(g, cx, y - h / 2, k))
        cx += adv * k
    return "".join(out)


def glowcap(sparkle=True, glow=True):
    b = path("M-24 88 C-30 58 -26 22 -20 -8 L20 -8 C26 22 30 58 24 88 Z", STEM)
    b += path("M-100 0 C-100 -58 -56 -98 0 -98 C56 -98 100 -58 100 0 C72 12 -72 12 -100 0 Z", TEAL)
    b += line("M-84 -2 C-54 8 54 8 84 -2", INK, 6)
    for cx, cy, r in ((-36, -62, 13), (22, -72, 10), (58, -32, 12), (-66, -24, 9), (-2, -30, 8)):
        b += circle(cx, cy, r, SPOT, 4)
    b += line("M-70 -54 C-58 -76 -38 -88 -18 -90", "#d6fff6", 8)
    c = rays(0, -30, 124, 150, (-155, -122, -90, -58, -25), TEAL_LIGHT, 7) if sparkle else ""
    g = ellipse(0, -30, 150, 135, "url(#glow-teal)", 0, "none") if glow else ""
    return Obj(glow=g, body=b, chalk=c)


def turnip():
    b = path("M-10 -46 C-32 -78 -48 -98 -62 -112 C-36 -108 -12 -86 0 -52 Z", LEAF[0])
    b += path("M10 -48 C22 -82 44 -106 72 -114 C62 -88 38 -66 18 -44 Z", LEAF[1])
    b += path("M0 -50 C-4 -78 0 -102 8 -120 C18 -98 16 -72 8 -48 Z", LEAF[2])
    b += path("M0 98 C-10 82 -16 76 -32 68 C-78 48 -88 -8 -52 -34 C-28 -52 28 -52 52 -34 "
              "C88 -8 78 48 32 68 C16 76 10 82 0 98 Z", TURNIP_BOTTOM)
    b += path("M-52 -34 C-28 -52 28 -52 52 -34 C68 -22 76 -4 76 8 C52 -8 -52 -8 -76 8 C-76 -6 -68 -22 -52 -34 Z",
              TURNIP_TOP)
    b += line("M-42 22 C-38 42 -24 58 -8 64", "#ffffff", 8)
    b += line("M-40 -26 C-26 -36 -6 -40 10 -40", "#dcb6e6", 7)
    return Obj(body=b)


def flame(x, y, h):
    k = h / 96
    outer = path("M0 0 C-26 0 -34 -26 -20 -50 C-16 -36 -6 -36 -6 -48 C-6 -70 8 -84 14 -96 "
                 "C16 -74 34 -64 30 -38 C36 -44 38 -50 36 -56 C50 -34 40 0 0 0 Z", FLAME, 9 / k)
    inner = path("M2 -4 C-12 -4 -16 -18 -8 -32 C-4 -24 2 -26 4 -36 C14 -24 18 -6 2 -4 Z", FLAME_IN, 6 / k)
    return at(outer + inner, x, y, k)


def stewpot(content=GRUEL, bits="gruel", steam=True):
    b = tube("M-92 118 L88 100", WOOD_DARK, 18) + tube("M-86 100 L92 118", WOOD, 18)
    b += flame(-58, 108, 84) + flame(60, 108, 80) + flame(0, 110, 104)
    b += path("M-112 -50 C-124 -52 -128 -30 -112 -28 L-96 -26 L-96 -48 Z", POT_RIM, 8)
    b += path("M112 -50 C124 -52 128 -30 112 -28 L96 -26 L96 -48 Z", POT_RIM, 8)
    b += path("M-90 -46 C-94 6 -56 36 0 36 C56 36 94 6 90 -46 Z", POT)
    b += line("M-66 -20 C-62 0 -48 16 -26 24", "#c4cad8", 9)
    b += ellipse(0, -46, 96, 28, POT_RIM)
    b += ellipse(0, -44, 78, 18, content)
    if bits == "gruel":
        b += circle(-24, -46, 8, SPOT, 4) + circle(20, -38, 6, SPOT, 4) + circle(44, -48, 5, SPOT, 4)
    else:
        b += path("M-46 -52 L-24 -56 L-20 -40 L-42 -36 Z", TURNIP_BOTTOM, 5)
        b += path("M6 -54 L28 -52 L26 -36 L4 -38 Z", TURNIP_TOP, 5)
        b += circle(46, -44, 6, "#f5e6c8", 4) + circle(-8, -38, 5, "#f5e6c8", 4)
    c = ""
    if steam:
        c += line("M-34 -82 C-50 -100 -20 -114 -36 -134 C-46 -146 -34 -156 -30 -162", STEAM, 8)
        c += line("M14 -80 C-2 -98 28 -112 12 -132 C2 -144 14 -154 18 -160", STEAM, 8)
        c += line("M58 -78 C46 -92 68 -104 56 -120", STEAM, 7)
    g = ellipse(0, 84, 120, 60, "url(#glow-fire)", 0, "none")
    return Obj(glow=g, body=b, chalk=c)


def dish(kind):
    b = ellipse(0, 50, 136, 50, PLATE)
    b += ellipse(0, 46, 104, 34, "none", 5, PLATE_RIM)
    b += path("M-92 -12 C-88 46 -50 74 0 74 C50 74 88 46 92 -12 Z", BOWL)
    b += line("M-70 20 C-62 40 -44 54 -22 60", "#cbc0e0", 8)
    b += ellipse(0, -12, 96, 30, BOWL_RIM)
    if kind == "gruel":
        b += ellipse(0, -11, 80, 19, GRUEL)
        b += circle(-34, -12, 8, SPOT, 4) + circle(26, -6, 6, SPOT, 4) + circle(2, -16, 5, SPOT, 4)
        cap = glowcap(sparkle=False, glow=False).at(40, -40, 0.42, 18)
        b += cap.layers["body"]
        g = ellipse(0, -10, 170, 110, "url(#glow-teal)", 0, "none")
    else:
        b += ellipse(0, -11, 80, 19, STEW)
        b += path("M-66 -16 L-46 -22 L-40 -6 L-60 0 Z", TURNIP_BOTTOM, 5)
        b += path("M42 -14 L62 -12 L60 4 L40 2 Z", TURNIP_TOP, 5)
        for x, y, r in ((-28, -24, -16), (14, -30, 8), (-6, -6, 2)):
            b += at(glowcap_slice(), x, y, 1.05, r)
        b += path("M24 -10 L44 -14 L48 2 L28 6 Z", TURNIP_BOTTOM, 5)
        g = ellipse(0, -20, 150, 90, "url(#glow-teal)", 0, "none")
    return Obj(glow=g, body=b)


def glowcap_slice():
    return (path("M-7 -2 L7 -2 L6 16 L-6 16 Z", STEM, 5)
            + path("M-26 0 C-26 -30 26 -30 26 0 C14 4 -14 4 -26 0 Z", TEAL, 6)
            + circle(-10, -12, 4, SPOT, 3) + circle(9, -15, 3, SPOT, 3))


def chop_board():
    b = path("M-120 -34 L116 -34 L134 30 L-138 30 Z", WOOD)
    b += path("M-138 30 L134 30 L134 54 L-138 54 Z", WOOD_DARK)
    b += line("M-104 -14 L-50 -14 M-36 16 L40 16 M60 -20 L100 -20", "#e3bd90", 6)
    for x, y, r in ((-88, 2, -10), (-34, 10, 6), (20, 0, -4)):
        b += at(glowcap_slice(), x, y, 1.5, r)
    knife = path("M-6 0 L118 -6 C126 -6 128 6 120 14 C84 30 30 26 -6 22 Z", "#d7dce4")
    knife += line("M8 6 L106 2", "#f4f6fa", 6)
    knife += path("M-80 -2 L-6 -4 L-6 24 L-80 22 C-90 20 -90 0 -80 -2 Z", "#8a5d3b")
    knife += circle(-64, 10, 4, "#d6b48e", 3) + circle(-34, 10, 4, "#d6b48e", 3)
    b += at(knife, 140, -58, 0.84, -40, flip=True)
    c = line("M158 -142 L170 -162 M186 -118 L208 -126 M130 -152 L128 -174", CHALK, 6)
    return Obj(body=b, chalk=c)


def arch_joints(outer_r, outer_cy, outer_ry, inner_r, inner_cy, inner_ry, angles):
    out = []
    for a in angles:
        t = math.radians(a)
        out.append(f"M{fmt(inner_r * math.cos(t))} {fmt(inner_cy - inner_ry * math.sin(t))} "
                   f"L{fmt(outer_r * math.cos(t))} {fmt(outer_cy - outer_ry * math.sin(t))}")
    return " ".join(out)


def gate(closed, uid):
    opening = "M-76 150 L-76 -34 C-76 -84 -42 -108 0 -108 C42 -108 76 -84 76 -34 L76 150 Z"
    b = path("M-120 150 L-120 -40 C-120 -112 -66 -150 0 -150 C66 -150 120 -112 120 -40 L120 150 Z", STONE)
    b += path(opening, HOLE)
    joints = ("M-120 96 L-76 96 M-120 40 L-76 40 M-120 -16 L-76 -16 M-98 96 L-98 150 M-98 -16 L-98 40 "
              "M120 96 L76 96 M120 40 L76 40 M120 -16 L76 -16 M98 40 L98 96 ")
    joints += arch_joints(120, -40, 110, 76, -34, 74, (162, 128, 101, 79, 52, 18))
    b += line(joints, INK, 6)
    b += line("M-108 130 L-108 110 M108 -30 C108 -60 96 -86 80 -104", STONE_LIGHT, 6)
    yb = 132 if closed else -46
    bars = ""
    for x in (-54, -18, 18, 54):
        bars += tube(f"M{x} -130 L{x} {yb}", IRON, 7)
    for y in range(yb - 22, -140, -56):
        bars += tube(f"M-80 {y} L80 {y}", IRON, 7)
    for x in (-54, -18, 18, 54):
        bars += path(f"M{x - 9} {yb - 2} L{x} {yb + 18} L{x + 9} {yb - 2} Z", IRON, 4)
    b += f'<clipPath id="gate-{uid}"><path d="{opening}"/></clipPath><g clip-path="url(#gate-{uid})">{bars}</g>'
    lamp_color = LAMP_RED if closed else LAMP_GREEN
    b += line("M0 -150 L0 -158", INK, 8)
    b += path("M-18 -200 L18 -200 L11 -214 L-11 -214 Z", "#6c6a78", 6)
    b += circle(0, -180, 25, lamp_color, 7)
    b += circle(-8, -188, 6, "#ffffff", 0, "none")
    c = rays(0, -180, 38, 54, (-180, -135, -45, 0), lamp_color, 7)
    g = circle(0, -180, 80, f"url(#glow-{'red' if closed else 'green'})", 0, "none")
    return Obj(glow=g, body=b, chalk=c)


def stopwatch():
    b = path("M-14 -94 L14 -94 L14 -78 L-14 -78 Z", IRON, 7)
    b += path("M-7 -78 L7 -78 L7 -64 L-7 -64 Z", IRON, 6)
    b += at(path("M-8 -14 L8 -14 L8 2 L-8 2 Z", IRON, 6), 52, -52, 1, 45)
    b += circle(0, 0, 66, CREAM)
    t = math.radians(240)
    ex, ey = 52 * math.sin(t), -52 * math.cos(t)
    b += path(f"M0 0 L0 -52 A52 52 0 1 1 {fmt(ex)} {fmt(ey)} Z", ELAPSED, 0, "none")
    ticks = []
    for i in range(12):
        a = math.radians(30 * i)
        ticks.append(f"M{fmt(54 * math.sin(a))} {fmt(-54 * math.cos(a))} L{fmt(62 * math.sin(a))} {fmt(-62 * math.cos(a))}")
    b += line(" ".join(ticks), INK, 5)
    b += line(f"M0 0 L{fmt(ex * 0.92)} {fmt(ey * 0.92)}", INK, 8)
    b += circle(0, 0, 7, INK, 0, "none")
    return Obj(body=b)


def counter():
    b = path("M-124 -12 L124 -12 L124 26 L-124 26 Z", WOOD)
    b += path("M-124 26 L124 26 L124 96 L-124 96 Z", STONE)
    b += line("M-124 60 L124 60 M-60 26 L-60 60 M40 26 L40 60 M-10 60 L-10 96 M90 60 L90 96 M-100 60 L-100 96", INK, 5)
    b += line("M-104 4 L-30 4 M20 8 L100 8", "#e3bd90", 6)
    return Obj(body=b)


def cart():
    b = ""
    for x in (-150, -90, -30, 30, 90, 150):
        b += path(f"M{x - 12} 60 L{x + 12} 60 L{x + 14} 78 L{x - 14} 78 Z", WOOD_DARK, 6)
    b += tube("M-180 62 L180 62", "#bfc5d0", 8)
    b += glowcap(sparkle=False, glow=False).at(-6, -54, 0.5, -8).layers["body"]
    b += path("M-92 -40 L92 -40 L78 40 L-78 40 Z", WOOD_DARK)
    b += line("M-86 -6 L86 -6", INK, 5) + line("M-82 18 L82 18", INK, 5)
    b += path("M-100 -52 L100 -52 L100 -36 L-100 -36 Z", IRON, 8)
    b += circle(-50, 48, 21, "#646979", 8) + circle(50, 48, 21, "#646979", 8)
    b += circle(-50, 48, 6, "#d4d8e0", 4) + circle(50, 48, 6, "#d4d8e0", 4)
    c = line("M-200 -20 L-136 -20 M-214 8 L-130 8 M-196 34 L-140 34", CHALK, 7)
    return Obj(body=b, chalk=c, glow=ellipse(-6, -80, 90, 70, "url(#glow-teal)", 0, "none"))


def rathole():
    hole = "M-72 110 L-72 18 C-72 -26 -40 -54 0 -54 C40 -54 72 -26 72 18 L72 110 Z"
    b = path("M-136 110 L-136 -6 C-136 -82 -76 -124 0 -124 C76 -124 136 -82 136 -6 L136 110 Z", STONE)
    b += path(hole, "#141317")
    joints = "M-136 60 L-72 60 M-136 10 L-74 10 M-104 60 L-104 110 M-110 10 L-110 60 M136 60 L72 60 M136 10 L74 10 M104 10 L104 60 M110 60 L110 110 "
    joints += arch_joints(136, -6, 118, 72, 18, 72, (160, 124, 96, 66, 28))
    b += line(joints, INK, 6)
    b += line("M-120 92 L-120 74 M118 -20 C116 -50 102 -76 84 -92", STONE_LIGHT, 6)
    for x in (-27, 27):
        b += ellipse(x, 32, 16, 13, YELLOW, 4)
        b += ellipse(x + 2, 33, 4, 9.5, INK, 0, "none")
    g = ellipse(0, 30, 70, 46, "url(#glow-yellow)", 0, "none")
    c = ""
    return Obj(glow=g, body=b, chalk=c)


def rat(pose="run", cap=True):
    leap = pose == "leap"
    b = ""
    if leap:
        b += tube("M-98 10 C-140 14 -170 34 -196 30 C-212 28 -222 16 -232 4", PINK, 10)
        b += ellipse(-112, 40, 24, 9, PINK, 6, rot=36)
        b += ellipse(-84, 48, 22, 8, PINK, 6, rot=28)
        b += ellipse(96, 24, 22, 8, PINK, 6, rot=-30)
        b += ellipse(76, 38, 20, 8, PINK, 6, rot=-18)
    else:
        b += tube("M-98 16 C-142 24 -172 0 -162 -30 C-154 -52 -178 -66 -198 -54", PINK, 10)
        b += ellipse(-62, 46, 20, 9, PINK, 6, rot=-12)
        b += ellipse(-24, 50, 18, 8, PINK, 6, rot=8)
        b += ellipse(48, 46, 18, 8, PINK, 6, rot=-8)
    b += path("M-106 20 C-114 -36 -62 -66 -6 -62 C38 -60 64 -40 76 -16 L84 26 C44 46 -58 52 -106 20 Z", RAT)
    b += line("M-84 26 C-40 40 26 40 66 26", RAT_BELLY, 9)
    b += line("M-80 -30 C-60 -46 -30 -52 -6 -50", "#c9c8d4", 7)
    b += path("M38 -44 C72 -64 112 -42 146 -8 C152 -2 150 8 142 10 C116 20 84 26 56 22 C38 10 32 -20 38 -44 Z",
              RAT_HEAD)
    if leap:
        b += at(ellipse(0, 0, 26, 17, RAT, 8) + ellipse(0, 0, 15, 9, PINK, 0, "none"), 44, -52, 1, -30)
        b += circle(96, -22, 12, "#ffffff", 5) + circle(100, -22, 5, INK, 0, "none")
    else:
        b += circle(56, -56, 24, RAT, 8) + ellipse(56, -56, 13, 15, PINK, 0, "none")
        b += circle(98, -22, 7, INK, 0, "none") + circle(100, -25, 2.5, "#ffffff", 0, "none")
    b += circle(146, 0, 8, PINK, 5)
    if cap:
        b += glowcap(sparkle=False, glow=False).at(160, 16, 0.46, 74).layers["body"]
    c = line("M134 4 L176 -10 M136 8 L180 8 M134 12 L172 26", CHALK, 3.5)
    return Obj(body=b, chalk=c)


def chef():
    b = tube("M-56 70 L-90 18 L-96 -34", JACKET, 26)
    b += circle(-98, -48, 18, PEACH, 8)
    b += tube("M58 70 L114 52 L156 34", JACKET, 26)
    b += circle(168, 30, 18, PEACH, 8)
    b += path("M-64 54 C-76 100 -70 148 -56 160 L56 160 C70 148 76 100 64 54 C40 38 -40 38 -64 54 Z", JACKET)
    b += circle(-16, 96, 4.5, INK, 0, "none") + circle(-16, 128, 4.5, INK, 0, "none")
    b += circle(16, 96, 4.5, INK, 0, "none") + circle(16, 128, 4.5, INK, 0, "none")
    b += path("M-26 48 L26 48 L0 74 Z", SCARF, 7)
    b += circle(0, 0, 54, PEACH)
    b += path("M-52 -12 C-58 -40 -40 -56 0 -58 C40 -56 58 -40 52 -12 C40 -30 -40 -30 -52 -12 Z", HAIR, 8)
    b += path("M-46 -50 L46 -50 L42 -80 L-42 -80 Z", HAT, 8)
    b += path("M-44 -78 C-86 -84 -82 -138 -42 -128 C-36 -172 36 -172 42 -128 C82 -138 86 -84 44 -78 Z", HAT)
    b += line("M-20 -86 C-22 -100 -18 -116 -12 -126 M20 -86 C22 -100 18 -116 12 -126", "#aebcc6", 5)
    b += line("M-34 -20 L-12 -12 M34 -20 L12 -12", INK, 6)
    b += circle(-20, -2, 5, INK, 0, "none") + circle(20, -2, 5, INK, 0, "none")
    b += ellipse(0, 12, 9, 7, "#e7a687", 4)
    b += ellipse(0, 34, 17, 14, "#5a2430", 5)
    b += ellipse(0, 41, 9, 5, "#ea8c9c", 0, "none")
    return Obj(body=b)


def shoo():
    pts = []
    n = 18
    for i in range(n):
        t = math.radians(360 * i / n - 90)
        r = 1.0 if i % 2 == 0 else 0.74
        pts.append(f"{fmt(150 * r * math.cos(t))} {fmt(88 * r * math.sin(t))}")
    b = path("M" + " L".join(pts) + " Z", YELLOW)
    b += letters("SHOO!", 0, 0, 52, INK, 9)
    return Obj(body=b)


def bang(x, y, h, color=YELLOW):
    return Obj(chalk=letters("!", x, y, h, color, 10))


def gruel_picture():
    p = Picture("howto-gruel", 11)
    p.add(glowcap().at(214, 432, 1.06))
    p.add(arrow(344, 444, 476, 444, -24))
    p.add(stewpot(GRUEL, "gruel").at(646, 428, 1.08))
    p.add(arrow(808, 444, 918, 444, -24))
    p.add(dish("gruel").at(1074, 426, 1.0))
    p.add(burst(1074, 436, 156, 126, n=14, start=-90, skip=(180,)))
    return p


def stew_picture():
    p = Picture("howto-stew", 23)
    p.add(turnip().at(185, 292, 0.8))
    p.add(arrow(282, 298, 402, 298, -16))
    p.add(stewpot(STEW, "stew").at(522, 300, 0.74))
    p.add(glowcap().at(185, 560, 0.78))
    p.add(arrow(282, 560, 392, 560, -16))
    p.add(chop_board().at(510, 576, 0.78))
    p.add(arrow(648, 304, 846, 396, -30))
    p.add(arrow(700, 552, 846, 468, 26))
    p.add(dish("stew").at(1060, 426, 1.0))
    p.add(burst(1060, 436, 156, 126, n=14, start=-90, skip=(180, 154, 206)))
    return p


def gates_picture():
    p = Picture("howto-gates", 37)
    p.add(gate(False, "open").at(158, 445, 0.74))
    p.add(stopwatch().at(392, 322, 0.8))
    p.add(Obj(chalk=letters("40s", 392, 438, 62, CHALK, 10)))
    p.add(arrow(270, 522, 514, 522, -14))
    p.add(gate(True, "shut").at(626, 445, 0.74))
    p.add(arrow(744, 420, 838, 320, -20))
    p.add(arrow(744, 476, 838, 552, 20))
    p.add(counter().at(1060, 360, 0.82))
    p.add(Obj(under=line("M932 352 Q1060 140 1188 352", CHALK, 7, 'stroke-dasharray="16 14"')))
    p.add(arrow(1170, 322, 1190, 356, 0, head=26))
    p.add(glowcap(sparkle=False).at(1060, 266, 0.46))
    p.add(cart().at(1066, 560, 0.74))
    return p


def rat_picture():
    p = Picture("howto-rat", 53)
    p.add(rathole().at(178, 450, 0.76))
    p.add(arrow(306, 456, 366, 456, -8))
    p.add(counter().at(516, 552, 0.66))
    p.add(rat("run").at(504, 510, 0.6))
    p.add(arrow(660, 470, 718, 470, -8))
    p.add(chef().at(826, 452, 0.8))
    p.add(shoo().at(966, 252, 0.6))
    p.add(rat("leap", cap=False).at(1150, 420, 0.6, -18))
    p.add(Obj(chalk=line("M1016 404 L1062 398 M1006 430 L1056 426 M1020 456 L1060 454", CHALK, 6)))
    p.add(bang(1178, 302, 60))
    return p


def render(p, preview_dir=None):
    svg_path = os.path.join(HERE, p.name + ".svg")
    png_path = os.path.join(HERE, p.name + ".png")
    with open(svg_path, "w") as f:
        f.write(p.svg())
    subprocess.run(["magick", "-background", "none", svg_path, "PNG32:" + png_path], check=True)
    size = subprocess.run(["magick", "identify", "-format", "%wx%h %[channels]", png_path],
                          capture_output=True, text=True, check=True).stdout
    trim = subprocess.run(["magick", png_path, "-alpha", "extract", "-threshold", "1%", "-format", "%@", "info:"],
                          capture_output=True, text=True, check=True).stdout
    x0, y0, x1, y1 = BOX
    bands = (f"{W}x{y0}+0+0", f"{W}x{H - y1}+0+{y1}", f"{x0}x{H}+0+0", f"{W - x1}x{H}+{x1}+0")
    spill = max(float(subprocess.run(["magick", png_path, "-crop", g, "+repage", "-alpha", "extract",
                                      "-format", "%[fx:maxima]", "info:"],
                                     capture_output=True, text=True, check=True).stdout) for g in bands)
    print(f"{p.name}: {size}  content {trim}  alpha outside box {spill:g}")
    if spill > 0:
        sys.exit(f"{p.name}: drawing spills outside the box")
    if preview_dir:
        os.makedirs(preview_dir, exist_ok=True)
        subprocess.run(["magick", "-size", f"{W}x{H}", "xc:#2b2b2b", png_path, "-composite",
                        "-fill", "none", "-stroke", "#555555",
                        "-draw", f"rectangle {BOX[0]},{BOX[1]} {BOX[2]},{BOX[3]}",
                        os.path.join(preview_dir, p.name + "-board.png")], check=True)


def main():
    preview_dir = sys.argv[1] if len(sys.argv) > 1 else None
    for p in (gruel_picture(), stew_picture(), gates_picture(), rat_picture()):
        render(p, preview_dir)


if __name__ == "__main__":
    main()
