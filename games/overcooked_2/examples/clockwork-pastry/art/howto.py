"""Clockwork Pastry instruction pictures. Run: python3 howto.py [preview_dir]

Writes howto-buns/cake/clockwork/cuckoo .svg and .png next to it: 1325x804, transparent, drawn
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
    "C": (44, ["M38 12 C32 2 6 0 4 29 C4 56 32 58 39 46"], []),
    "U": (44, ["M5 2 L5 40 C5 58 37 58 37 40 L37 2"], []),
    "K": (42, ["M5 2 L5 56 M37 2 L6 32 L38 56"], []),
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

DOUGH = "#f6e8c8"
CRUST = "#e0943a"
CRUST_HI = "#f6c46e"
SCORE = "#fbe9c2"
CREAM_W = "#fffaf0"
CHERRY_R = "#d71f3a"
CHERRY_D = "#a8122c"
LEAFG = "#8fc43e"
BRASS = "#e8b84a"
BRASS_D = "#b8862a"
WOODB = "#8a4f2a"
WOODL = "#c98a5a"
ENAMELB = "#7fb0d8"
FACE = "#fbf3df"
FEATHER = "#b86a32"
BEAK = "#f6b21c"
LANE = "#f2a35e"


def dough_ball():
    b = path("M-90 50 C-100 -10 -50 -60 0 -60 C50 -60 100 -10 90 50 C60 64 -60 64 -90 50 Z", DOUGH)
    b += line("M-50 -24 C-30 -40 0 -44 24 -40", "#fffaf0", 10)
    return Obj(body=b)


def bun():
    b = path("M-96 40 C-100 -30 -50 -70 0 -70 C50 -70 100 -30 96 40 C60 54 -60 54 -96 40 Z", CRUST)
    b += line("M-66 -22 C-40 -52 40 -52 66 -22", CRUST_HI, 12)
    b += line("M0 -52 L0 -14 L28 -2", SCORE, 10)
    return Obj(body=b)


def oven(with_bun=False, glow=True):
    b = path("M-120 -150 L120 -150 L120 10 L-120 10 Z", WOODB)
    b += circle(0, -86, 52, FACE)
    b += circle(0, -86, 52, "none", 8, BRASS)
    b += line("M0 -86 L0 -122 M0 -86 L24 -76", INK, 7)
    b += path("M-140 10 L140 10 L150 60 L-150 60 Z", BRASS)
    b += line("M-110 34 L110 34", "#ff9a2e", 12)
    g = ""
    if glow:
        g = ellipse(0, 30, 170, 60, "url(#glow-fire)", 0, "none")
    o = Obj(glow=g, body=b)
    if with_bun:
        o.layers["body"] += bun().at(0, -6, 0.7).layers["body"]
    return o


def jug():
    b = line("M58 -60 C100 -60 102 0 62 10", INK, 22) + line("M58 -60 C100 -60 102 0 62 10", BRASS, 9)
    b += path("M-50 -80 L50 -80 L56 70 C30 82 -30 82 -56 70 Z", ENAMELB)
    b += path("M-58 -94 L58 -94 L50 -72 L-50 -72 Z", BRASS)
    b += path("M-54 10 L54 10 L54 26 L-54 26 Z", BRASS, 6)
    b += ellipse(0, -92, 44, 9, CREAM_W, 6)
    return Obj(body=b)


def whisk_stand(cream=False):
    b = path("M-120 40 L120 40 L120 70 L-120 70 Z", WOODL)
    b += path("M-90 0 C-80 40 80 40 90 0 Z", BRASS)
    b += tube("M80 30 L80 -150 L0 -150", BRASS_D, 14)
    b += line("M0 -150 L0 -60", INK, 8)
    b += path("M0 -70 C-34 -60 -30 -10 0 -4 C30 -10 34 -60 0 -70 Z", "none", 6)
    if cream:
        b += swirl().at(0, -8, 0.55).layers["body"]
    return Obj(body=b)


def swirl():
    b = path("M-70 30 C-84 8 -64 -14 -44 -12 C-48 -40 -16 -54 0 -42 C12 -72 54 -62 48 -30 C74 -30 84 0 66 24 C36 38 -36 38 -70 30 Z", CREAM_W)
    b += path("M-12 -42 C-4 -74 16 -84 22 -90 C30 -70 24 -52 14 -40", CREAM_W, 8)
    b += line("M-40 0 C-20 8 24 8 46 -6", "#d8cfc0", 7)
    return Obj(body=b)


def cherries():
    b = line("M-30 20 C-24 -30 -4 -66 20 -86", INK, 9) + line("M40 30 C34 -20 30 -60 20 -86", INK, 9)
    b += path("M20 -86 C40 -104 72 -100 84 -84 C60 -70 36 -72 20 -86 Z", LEAFG, 8)
    b += circle(-34, 52, 42, CHERRY_R) + circle(44, 62, 40, CHERRY_D)
    b += ellipse(-48, 36, 10, 7, "#ff9a9a", 0, "none") + ellipse(30, 46, 9, 6, "#ff9a9a", 0, "none")
    return Obj(body=b)


def halves():
    b = ""
    for x, y, r in ((-40, 0, -10), (30, -10, 15), (0, 30, 5)):
        b += at(path("M-34 0 C-34 -30 34 -30 34 0 Z", CHERRY_R, 8) + ellipse(0, 0, 34, 12, "#f08a7a", 7), x, y, 1.0, r)
    return Obj(body=b)


def board():
    b = path("M-120 -50 L120 -50 L120 50 L-120 50 Z", "#efe2c4")
    b += line("M60 -36 L104 -36", "#9a8a6a", 8)
    return Obj(body=b)


def plus(x, y):
    return Obj(chalk=line(f"M{x - 26} {y} L{x + 26} {y} M{x} {y - 26} L{x} {y + 26}", CHALK, 10))


def dish(parts):
    b = ellipse(0, 40, 150, 46, "#e7dfc7") + ellipse(0, 34, 112, 30, "#f3ecd8", 6, "#cfc5a8")
    o = Obj(body=b)
    if "bun" in parts:
        o.layers["body"] += bun().at(0, 34, 0.95).layers["body"]
    if "cream" in parts:
        o.layers["body"] += swirl().at(-6 if "cherry" in parts else 0, -38, 0.8).layers["body"]
    if "cherry" in parts:
        o.layers["body"] += cherries().at(46, -70, 0.5).layers["body"]
    return o


def clock_face(r=120, hand=-60):
    b = circle(0, 0, r, FACE)
    b += circle(0, 0, r - 10, "none", 9, BRASS)
    for k in range(12):
        a = math.radians(30 * k)
        b += line(f"M{fmt(math.sin(a) * (r - 34))} {fmt(-math.cos(a) * (r - 34))} L{fmt(math.sin(a) * (r - 18))} {fmt(-math.cos(a) * (r - 18))}", INK, 7 if k % 3 == 0 else 4)
    a = math.radians(hand)
    b += line(f"M0 0 L{fmt(math.sin(a) * r * 0.72)} {fmt(-math.cos(a) * r * 0.72)}", INK, 9)
    b += line(f"M0 0 L{fmt(r * 0.42)} {fmt(r * 0.1)}", INK, 11)
    b += circle(0, 0, 10, BRASS, 5)
    return Obj(body=b)


def bird(open_beak=True):
    b = path("M-70 10 C-70 -34 -24 -56 12 -46 C48 -34 58 0 46 34 C22 56 -46 56 -70 10 Z", FEATHER)
    b += path("M-66 -2 L-118 -26 L-112 16 Z", "#8a4a22", 8)
    b += path("M-36 4 C-14 -10 14 -6 28 10", "none", 7)
    b += circle(30, -58, 34, FEATHER)
    if open_beak:
        b += path("M58 -66 L104 -82 L62 -54 Z", BEAK, 6) + path("M60 -52 L100 -36 L58 -44 Z", BEAK, 6)
    else:
        b += path("M58 -66 L100 -58 L58 -48 Z", BEAK, 6)
    b += circle(40, -66, 6, INK, 0, "none")
    return Obj(body=b)


def house():
    b = path("M-110 -40 L110 -40 L110 90 L-110 90 Z", WOODB)
    b += path("M-140 -30 L0 -130 L140 -30 Z", "#b8322a")
    b += path("M-60 -10 L60 -10 L60 70 L-60 70 Z", "#1a120c", 6)
    b += path("M-60 -10 L-110 -24 L-110 64 L-60 70 Z", "#3f8a5a", 6) + path("M60 -10 L110 -24 L110 64 L60 70 Z", "#3f8a5a", 6)
    return Obj(body=b)


def counter_top(w=110, h=80, fill=WOODL):
    return path(f"M{-w / 2} {-h / 2} L{w / 2} {-h / 2} L{w / 2} {h / 2} L{-w / 2} {h / 2} Z", fill, 7)


def turntable():
    b = ellipse(0, 20, 230, 120, "#d49b5f") + ellipse(0, 20, 230, 120, "none", 7, BRASS)
    b += at(counter_top(), -60, -20) + at(counter_top(110, 80, "#efe2c4"), 60, -20)
    b += at(counter_top(), 60, 60) + at(counter_top(110, 80, BRASS), -60, 60)
    b += circle(0, 20, 24, BRASS, 6)
    return Obj(body=b)


def gear_shape(cx, cy, r, teeth, fill=BRASS):
    pts = []
    n = teeth * 4
    for i in range(n):
        a = 2 * math.pi * i / n
        rr = r if (i % 4) in (1, 2) else r * 0.8
        pts.append(f"{fmt(cx + rr * math.cos(a))} {fmt(cy + rr * math.sin(a))}")
    return path("M" + " L".join(pts) + " Z", fill, 7) + circle(cx, cy, r * 0.3, BRASS_D, 6)


def pendulum_scene(angle):
    b = path("M-26 -230 L26 -230 L26 150 L-26 150 Z", WOODB)
    b += path("M-26 -250 L210 -250 L210 -222 L-26 -222 Z", WOODB)
    b += circle(0, -268, 58, FACE) + circle(0, -268, 58, "none", 8, BRASS)
    b += line("M0 -268 L0 -300 M0 -268 L22 -258", INK, 7)
    pivot = (200, -236)
    a = math.radians(angle)
    bx, by = pivot[0] + math.sin(a) * 300, pivot[1] + math.cos(a) * 300
    b += line(f"M{pivot[0]} {pivot[1]} L{fmt(bx)} {fmt(by)}", INK, 18) + line(f"M{pivot[0]} {pivot[1]} L{fmt(bx)} {fmt(by)}", BRASS, 8)
    b += circle(bx, by, 50, BRASS) + circle(bx, by, 18, "#fff2b0", 6)
    b += gear_shape(pivot[0], pivot[1], 36, 10)
    return Obj(body=b)


def chef_knocked(x, y, s, r):
    return chef().at(x, y, s, r)


def lane_stripe(x0, x1, y):
    g = path(f"M{x0} {y - 34} L{x1} {y - 34} L{x1} {y + 34} L{x0} {y + 34} Z", "url(#glow-fire)", 0, "none")
    c = ""
    for x in range(int(x1) - 60, int(x0), -110):
        c += line(f"M{x} {y - 22} L{x - 34} {y} L{x} {y + 22}", LANE, 10)
    return Obj(glow=g, chalk=c)


def buns_picture():
    p = Picture("howto-buns", 61)
    p.add(dough_ball().at(170, 300, 0.8))
    p.add(arrow(270, 300, 330, 300, -10))
    p.add(oven(True).at(470, 330, 0.75))
    p.add(arrow(600, 300, 660, 300, -10))
    p.add(bun().at(760, 300, 0.8))
    p.add(jug().at(170, 540, 0.75))
    p.add(arrow(270, 540, 330, 540, -10))
    p.add(whisk_stand(True).at(470, 580, 0.75))
    p.add(arrow(600, 540, 660, 540, -10))
    p.add(swirl().at(760, 548, 0.9))
    p.add(arrow(870, 310, 950, 390, -14))
    p.add(arrow(870, 540, 950, 470, 14))
    p.add(dish(["bun", "cream"]).at(1110, 440, 0.85))
    p.add(burst(1110, 430, 150, 130, n=14, start=-90, skip=(180,)))
    return p


def cake_picture():
    p = Picture("howto-cake", 67)
    p.add(bun().at(170, 430, 0.85))
    p.add(plus(290, 420))
    p.add(swirl().at(400, 430, 0.95))
    p.add(plus(510, 420))
    p.add(board().at(650, 450, 0.8))
    p.add(halves().at(650, 430, 0.9))
    p.add(arrow(780, 420, 870, 420, -14))
    p.add(dish(["bun", "cream", "cherry"]).at(1060, 450, 0.95))
    p.add(burst(1060, 420, 170, 150, n=14, start=-90, skip=(180,)))
    return p


def clockwork_picture():
    p = Picture("howto-clockwork", 71)
    p.add(clock_face(80, 0).at(150, 300, 1.0))
    p.add(arrow(240, 310, 300, 380, -12))
    p.add(turntable().at(410, 470, 0.85))
    p.add(Obj(chalk=line("M250 400 C300 330 520 330 570 400", CHALK, 9) + line("M570 400 L540 392 M570 400 L566 370", CHALK, 9)))
    p.add(pendulum_scene(-24).at(780, 440, 0.8))
    p.add(Obj(chalk=line("M790 600 C860 660 1030 660 1100 600", CHALK, 8, 'stroke-dasharray="18 16"')))
    p.add(chef().at(1140, 470, 0.55, 24))
    p.add(Obj(chalk=line("M1060 420 L1100 412 M1052 450 L1096 448 M1064 480 L1098 482", CHALK, 6)))
    p.add(bang(1210, 330, 56))
    return p


def cuckoo_picture():
    p = Picture("howto-cuckoo", 79)
    p.add(clock_face(90, 0).at(200, 470, 1.0))
    p.add(house().at(200, 300, 0.7))
    p.add(bird().at(280, 260, 0.7))
    p.add(Obj(chalk=letters("CUCKOO!", 470, 230, 46, YELLOW, 8)))
    p.add(arrow(330, 300, 520, 560, -60, dashed=True))
    p.add(lane_stripe(500, 1250, 590))
    p.add(Obj(chalk=line("M560 560 L1180 560", CHALK, 8, 'stroke-dasharray="18 16"')))
    p.add(bird(False).at(720, 536, 0.66, -6, True))
    p.add(Obj(chalk=line("M800 500 L870 500 M812 530 L890 530 M800 560 L866 560", CHALK, 7)))
    p.add(chef().at(980, 470, 0.55, -20))
    p.add(bang(1060, 330, 56))
    return p


def bang(x, y, h, color=YELLOW):
    return Obj(chalk=letters("!", x, y, h, color, 10))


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
    for p in (buns_picture(), cake_picture(), clockwork_picture(), cuckoo_picture()):
        render(p, preview_dir)


if __name__ == "__main__":
    main()
