"""Sky Galley instruction pictures. Run: python3 howto.py [preview_dir]

Writes howto-trout/berries/wind/polly .svg and .png next to it: 1325x804, transparent, drawn
only inside x 40-1285, y 165-655 (the game draws its own blackboard, title, caption and
page counter around them). Same chalk filters as the Dungeon Larder pictures.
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
LAMP_GREEN = "#93e38a"
LAMP_RED = "#f27d6e"
YELLOW = "#f4d572"
FLAME = "#f0a35e"
FLAME_IN = "#f6d77e"
TROUT = "#7fa9cc"
TROUT_DARK = "#5c86ab"
BELLY = "#eef1f4"
STRIPE = "#f08aa0"
FLESH = "#f4a688"
FLESH_LIGHT = "#ffd0b8"
SMOKED = "#cf7d3c"
SMOKED_LIGHT = "#f0b06a"
BERRY = "#f6a03c"
BERRY_LIGHT = "#ffd28a"
LEAF = ("#8cc65a", "#a2d46e", "#95cd63")
BRASS = "#e2b04f"
BRASS_LIGHT = "#ffe7a3"
BRASS_DARK = "#b57d2a"
EMBER = "#f07a3a"
WOOD = "#cc9c68"
WOOD_DARK = "#9c6e47"
NAVY = "#3f6f8c"
NAVY_DARK = "#2a5068"
PLATE = "#e7dfc7"
PLATE_RIM = "#cfc5a8"
CANVAS = "#f3ead6"
RED = "#dc4a3c"
SKY = "#8cc8f0"
SKY_DEEP = "#5aa4dc"
CLOUD = "#eef2f6"
STORM = "#8e97aa"
STORM_DARK = "#6c7488"
BOLT = "#fff17a"
ROPE = "#d9b779"
IRON = "#aeacbd"
SMOKE = "#dfe4ea"
PARROT = "#e5433a"
WING_Y = "#f8cf3a"
WING_G = "#4fb85a"
WING_B = "#3f7fe0"
BEAK = "#f4ecd6"
PEACH = "#f2c6a3"
HAIR = "#9b6a45"
HAT = "#e6edf1"
JACKET = "#bdd7e3"
SCARF = "#86c46e"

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
                            ("yellow", YELLOW, 0.45), ("fire", FLAME, 0.4), ("sky", SKY, 0.45)))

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


def trout():
    b = path("M118 0 L176 -46 C168 -18 168 18 176 46 Z", TROUT_DARK)
    b += path("M-20 -52 L8 -96 L44 -50 Z", TROUT_DARK, 8)
    b += path("M10 46 L34 80 L52 44 Z", TROUT_DARK, 7)
    b += path("M-150 4 C-140 -46 -70 -64 0 -62 C64 -60 112 -30 128 0 C112 30 64 58 0 60 C-70 62 -142 44 -150 4 Z", TROUT)
    b += path("M-146 14 C-120 50 -40 58 10 56 C64 54 104 30 124 6 C90 22 40 30 -10 30 C-70 30 -120 24 -146 14 Z",
              BELLY, 0, "none")
    b += line("M-132 0 C-80 -12 20 -12 120 -2", STRIPE, 13)
    b += line("M-100 -6 C-60 -16 0 -18 40 -14", "#ffc2cf", 5)
    b += line("M-88 -30 C-88 -10 -88 10 -94 26", INK, 7)
    for x, y in ((-30, -38), (6, -44), (44, -36), (-12, -26), (26, -30)):
        b += circle(x, y, 4.5, TROUT_DARK, 0, "none")
    b += circle(-114, -14, 13, "#ffffff", 6) + circle(-117, -14, 6, INK, 0, "none")
    b += line("M-148 10 C-140 14 -132 14 -126 10", INK, 6)
    return Obj(body=b)


def fillet(smoked=False):
    fill, light = (SMOKED, SMOKED_LIGHT) if smoked else (FLESH, FLESH_LIGHT)
    b = path("M-80 6 C-80 -24 -40 -34 10 -32 C54 -30 82 -16 84 6 C82 26 50 34 0 34 C-50 34 -80 28 -80 6 Z", fill)
    b += line("M-50 -10 C-30 -18 0 -20 30 -16 M-56 10 C-30 4 10 2 50 6", light, 6)
    if smoked:
        b += line("M-40 -26 L-30 30 M0 -30 L8 32 M40 -24 L46 28", "#8a4a1e", 7)
    return Obj(body=b)


def berry(r=26):
    b = circle(0, 0, r, BERRY)
    for dx, dy in ((-0.45, -0.35), (0.3, -0.45), (0.5, 0.2), (-0.1, 0.45), (-0.5, 0.25), (0.05, -0.02)):
        b += circle(dx * r, dy * r, r * 0.3, BERRY_LIGHT, 3)
    return b


def berries():
    b = path("M-6 -66 C-34 -100 -60 -98 -80 -86 C-56 -70 -30 -66 -6 -66 Z", LEAF[0], 7)
    b += path("M6 -66 C30 -100 58 -100 80 -90 C56 -72 32 -66 6 -66 Z", LEAF[1], 7)
    b += line("M0 -64 L0 -88", "#6a9a3a", 8)
    b += at(berry(36), -40, -6) + at(berry(36), 40, -6) + at(berry(38), 0, -40) + at(berry(36), 0, 34)
    return Obj(body=b)


def half_berry():
    b = path("M-24 6 C-24 -18 24 -18 24 6 Z", BERRY, 6)
    b += line("M-24 6 L24 6", INK, 6)
    b += path("M-16 2 C-14 -8 14 -8 16 2 Z", BERRY_LIGHT, 0, "none")
    return b


def board(kind):
    b = path("M-120 -34 L116 -34 L134 30 L-138 30 Z", WOOD)
    b += path("M-138 30 L134 30 L134 54 L-138 54 Z", WOOD_DARK)
    b += line("M-104 -14 L-50 -14 M-36 16 L40 16 M60 -20 L100 -20", "#e3bd90", 6)
    if kind == "trout":
        b += fillet().at(-40, -4, 0.62, -6).layers["body"] + fillet().at(44, 4, 0.58, 8).layers["body"]
    else:
        for x, y, r in ((-76, 0, -8), (-24, 8, 6), (28, -2, -4), (74, 10, 4)):
            b += at(half_berry(), x, y, 1.15, r)
    knife = path("M-6 0 L118 -6 C126 -6 128 6 120 14 C84 30 30 26 -6 22 Z", "#d7dce4")
    knife += line("M8 6 L106 2", "#f4f6fa", 6)
    knife += path("M-80 -2 L-6 -4 L-6 24 L-80 22 C-90 20 -90 0 -80 -2 Z", "#8a5d3b")
    knife += circle(-64, 10, 4, "#d6b48e", 3) + circle(-34, 10, 4, "#d6b48e", 3)
    b += at(knife, 140, -58, 0.84, -40, flip=True)
    c = line("M158 -142 L170 -162 M186 -118 L208 -126 M130 -152 L128 -174", CHALK, 6)
    return Obj(body=b, chalk=c)


def smokebox(busy=True):
    b = tube("M-70 92 L-80 130 M70 92 L80 130", IRON, 10)
    b += path("M48 -96 L48 -168 L84 -168 L84 -90 Z", BRASS_DARK, 8)
    b += path("M40 -176 L92 -176 L92 -160 L40 -160 Z", BRASS, 7)
    b += path("M-112 -60 C-112 -104 -70 -116 0 -116 C70 -116 112 -104 112 -60 L112 70 C112 96 70 104 0 104 "
              "C-70 104 -112 96 -112 70 Z", BRASS)
    b += line("M-112 -30 L112 -30 M-112 62 L112 62", BRASS_DARK, 8)
    b += line("M-90 -88 C-60 -100 -20 -104 20 -104", BRASS_LIGHT, 9)
    for x in (-96, 96):
        for y in (-48, 14, 46):
            b += circle(x, y, 5, BRASS_DARK, 0, "none")
    b += path("M-52 -8 L52 -8 L52 52 L-52 52 Z", "#5a3a22", 8)
    b += circle(0, 22, 22, EMBER if busy else "#7a4a2a", 7)
    b += circle(0, 22, 10, YELLOW if busy else "#9a6a3a", 0, "none")
    g = ellipse(0, 22, 90, 70, "url(#glow-fire)", 0, "none") if busy else ""
    c = ""
    if busy:
        c += line("M66 -186 C48 -206 80 -222 62 -244 C50 -258 66 -270 70 -278", SMOKE, 9)
        c += line("M92 -190 C82 -206 104 -218 94 -236", SMOKE, 7)
        c += line("M40 -192 C28 -206 46 -218 36 -232", SMOKE, 7)
    return Obj(glow=g, body=b, chalk=c)


def dish(berry_side):
    b = ellipse(0, 30, 136, 50, PLATE)
    b += ellipse(0, 26, 104, 34, "none", 5, PLATE_RIM)
    b += fillet(True).at(-14 if berry_side else 0, 10, 1.0, -4).layers["body"]
    b += path("M30 -14 C44 -34 66 -34 74 -22 C60 -12 44 -10 30 -14 Z", LEAF[0], 6)
    if berry_side:
        for x, y, r in ((66, 22, 0), (92, 6, -10), (88, 34, 8)):
            b += at(half_berry(), x, y, 1.0, r)
    c = line("M-30 -54 C-40 -70 -22 -80 -32 -96 M10 -56 C0 -72 18 -82 8 -98", SMOKE, 7)
    g = ellipse(0, 10, 160, 90, "url(#glow-yellow)", 0, "none")
    return Obj(glow=g, body=b, chalk=c)


def sail(fill=1.0):
    b = tube("M-96 150 L-96 -170", WOOD_DARK, 16)
    b += tube("M-110 -150 L120 -150", WOOD_DARK, 12) + tube("M-110 118 L110 118", WOOD_DARK, 10)
    k = 70 * fill
    b += path(f"M-92 -144 C{fmt(-20 + k)} -150 {fmt(60 + k)} -150 116 -144 C{fmt(116 + k)} -60 {fmt(116 + k)} 40 108 112 "
              f"C60 118 -20 118 -92 112 C{fmt(-92 + k * 0.6)} 40 {fmt(-92 + k * 0.6)} -60 -92 -144 Z", CANVAS)
    b += path(f"M-92 -50 C{fmt(-92 + k * 0.6)} -50 {fmt(116 + k)} -52 {fmt(118 + k * 0.95)} -50 "
              f"L{fmt(118 + k * 0.95)} 10 C{fmt(116 + k)} 12 {fmt(-92 + k * 0.6)} 10 -92 10 Z", RED, 6)
    b += line("M-60 -120 C-40 -126 0 -128 40 -126", "#ffffff", 7)
    return Obj(body=b)


def streaks(x, y, n=4, length=120):
    out = ""
    for i in range(n):
        yy = y + i * 34
        xx = x + (i % 2) * 30
        out += line(f"M{fmt(xx)} {fmt(yy)} C{fmt(xx + length * 0.4)} {fmt(yy - 10)} {fmt(xx + length * 0.7)} {fmt(yy + 8)} "
                    f"{fmt(xx + length)} {fmt(yy)}", CHALK, 7)
    return Obj(chalk=out)


def hatch():
    b = path("M-150 -60 L150 -60 L150 60 L-150 60 Z", SKY_DEEP)
    b += path("M-140 -50 L140 -50 L140 50 L-140 50 Z", SKY, 0, "none")
    b += ellipse(-60, 10, 56, 20, CLOUD, 5) + ellipse(70, -16, 48, 16, CLOUD, 5)
    b += line("M-150 -60 L150 -60 M-150 60 L150 60", BRASS, 10)
    g = ellipse(0, 0, 190, 90, "url(#glow-sky)", 0, "none")
    return Obj(glow=g, body=b)


def navy_counter():
    b = path("M-90 -16 L90 -16 L90 16 L-90 16 Z", NAVY)
    b += path("M-90 16 L90 16 L90 70 L-90 70 Z", NAVY_DARK)
    b += line("M-90 -2 L90 -2", BRASS, 6)
    return Obj(body=b)


def crane():
    b = path("M-30 210 L30 210 L22 -150 L-22 -150 Z", WOOD_DARK)
    b += line("M-24 120 L24 60 M-24 0 L24 -60", INK, 6)
    b += tube("M0 -140 L300 -170", BRASS_DARK, 14)
    b += circle(0, -140, 18, BRASS, 7)
    b += line("M296 -168 L296 -30", ROPE, 7)
    b += line("M296 -30 L250 0 M296 -30 L342 0", ROPE, 6)
    b += path("M236 0 L356 0 L356 20 L236 20 Z", WOOD, 7)
    b += path("M256 -48 L336 -48 L336 0 L256 0 Z", "#b07440", 7)
    b += line("M256 -24 L336 -24", INK, 5)
    return Obj(body=b)


def parrot(alarm=True):
    b = path("M-14 70 L-40 150 L-10 150 L4 80 Z", WING_B, 7)
    b += path("M-6 76 L-12 154 L14 150 L12 80 Z", PARROT, 7)
    b += path("M-46 20 C-50 -30 -24 -64 8 -62 C40 -60 52 -24 46 26 C40 70 14 92 -6 90 C-30 88 -44 60 -46 20 Z", PARROT)
    wing = path("M-40 -6 C-70 -40 -120 -36 -150 -10 C-120 0 -90 6 -40 22 Z", WING_Y, 7)
    wing += path("M-40 4 C-80 -10 -118 0 -146 22 C-112 26 -82 24 -40 26 Z", WING_G, 7)
    wing += path("M-40 16 C-76 20 -104 36 -122 54 C-90 50 -64 42 -40 34 Z", WING_B, 7)
    b += wing if alarm else path("M-36 -10 C-56 10 -52 50 -30 70 C-10 50 -10 10 -36 -10 Z", WING_G, 7)
    b += at(wing, 6, 0, 1, 0, flip=True) if alarm else ""
    b += circle(10, -78, 40, PARROT)
    b += ellipse(22, -82, 18, 16, BEAK, 5)
    b += circle(24, -84, 7, INK, 0, "none") + circle(26, -87, 2.5, "#ffffff", 0, "none")
    b += path("M44 -92 C76 -92 82 -60 64 -44 C60 -56 54 -64 44 -66 Z", BEAK, 7)
    b += path("M44 -66 C54 -64 60 -56 62 -48 C52 -50 46 -56 44 -66 Z", "#2a2730", 5)
    b += tube("M-16 88 L-16 106 M12 88 L12 106", "#8a8a96", 6)
    return Obj(body=b)


def storm_cloud():
    b = path("M-150 40 C-190 40 -196 -20 -150 -26 C-150 -80 -80 -96 -50 -60 C-30 -110 60 -110 70 -56 "
             "C110 -84 170 -50 150 0 C196 6 190 40 150 40 Z", STORM)
    b += line("M-130 20 C-60 30 60 30 140 20", STORM_DARK, 8)
    b += line("M-120 -30 C-110 -50 -90 -60 -70 -56", "#b8c0d0", 7)
    return Obj(body=b)


def bolt():
    b = path("M10 0 L-40 110 L4 104 L-30 220 L60 80 L16 88 L52 0 Z", BOLT, 8)
    g = ellipse(0, 120, 120, 150, "url(#glow-yellow)", 0, "none")
    return Obj(glow=g, body=b)


def chef_carry():
    c = chef()
    c.layers["body"] += ellipse(172, 14, 64, 22, PLATE, 7) + fillet(True).at(172, 2, 0.6).layers["body"]
    return c


def trout_picture():
    p = Picture("howto-trout", 11)
    p.add(trout().at(175, 430, 0.7))
    p.add(arrow(306, 430, 360, 430, -14))
    p.add(board("trout").at(482, 456, 0.68))
    p.add(arrow(612, 430, 668, 430, -14))
    p.add(smokebox().at(788, 448, 0.78))
    p.add(arrow(910, 430, 966, 430, -14))
    p.add(dish(False).at(1122, 438, 0.8))
    p.add(burst(1122, 440, 118, 96, n=14, start=-90, skip=(180,)))
    return p


def berries_picture():
    p = Picture("howto-berries", 23)
    p.add(trout().at(168, 300, 0.55))
    p.add(arrow(268, 298, 344, 298, -12))
    p.add(smokebox().at(456, 330, 0.62))
    p.add(berries().at(168, 556, 0.72))
    p.add(arrow(268, 560, 344, 560, -12))
    p.add(board("berries").at(466, 572, 0.68))
    p.add(arrow(578, 300, 830, 396, -30))
    p.add(arrow(620, 548, 830, 466, 26))
    p.add(dish(True).at(1060, 430, 1.0))
    p.add(burst(1060, 432, 150, 116, n=14, start=-90, skip=(180, 154, 206)))
    return p


def wind_picture():
    p = Picture("howto-wind", 37)
    p.add(sail(1.0).at(186, 400, 0.78))
    p.add(streaks(80, 250, 3, 90))
    p.add(chef().at(470, 470, 0.6, 14))
    p.add(streaks(310, 420, 3, 70))
    p.add(arrow(540, 600, 650, 600, -10))
    p.add(navy_counter().at(806, 560, 0.62))
    p.add(hatch().at(990, 572, 0.58))
    p.add(navy_counter().at(1178, 560, 0.62))
    p.add(crane().at(860, 380, 0.62))
    p.add(Obj(under=line("M806 520 Q990 330 1172 520", CHALK, 7, 'stroke-dasharray="16 14"')))
    p.add(arrow(1150, 494, 1174, 524, 0, head=24))
    return p


def polly_picture():
    p = Picture("howto-polly", 53)
    p.add(navy_counter().at(200, 560, 0.9))
    p.add(fillet(True).at(150, 530, 0.5))
    p.add(parrot(True).at(230, 430, 0.82))
    p.add(Obj(chalk=letters("!", 330, 260, 64, YELLOW, 10) + letters("!", 120, 270, 50, YELLOW, 9)))
    p.add(arrow(370, 470, 450, 470, -12))
    p.add(chef_carry().at(530, 440, 0.7))
    p.add(arrow(690, 470, 760, 470, -12))
    p.add(storm_cloud().at(1010, 250, 0.9))
    p.add(bolt().at(1000, 300, 0.95))
    p.add(navy_counter().at(1000, 560, 0.9))
    p.add(burst(1000, 520, 110, 50, n=12, start=-90, skip=(90,), color=BOLT))
    return p


def main():
    preview_dir = sys.argv[1] if len(sys.argv) > 1 else None
    for p in (trout_picture(), berries_picture(), wind_picture(), polly_picture()):
        render(p, preview_dir)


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


if __name__ == "__main__":
    main()
