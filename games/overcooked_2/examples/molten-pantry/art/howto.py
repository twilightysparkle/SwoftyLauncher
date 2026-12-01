"""Molten Forge instruction pictures. Run: python3 howto.py [preview_dir]

Writes howto-jacket/platter/lava/ember .svg and .png next to it: 1325x804, transparent, drawn
only inside x 40-1285, y 165-655, with the same chalk filters as the Dungeon Larder pictures.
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
LAMP_GREEN = "#93e38a"
LAMP_RED = "#f27d6e"
YELLOW = "#f4d572"
FLAME = "#f0a35e"
FLAME_IN = "#f6d77e"
IRON = "#aeacbd"
CREAM = "#efe6cc"
ELAPSED = "#f2c27e"
WOOD = "#cc9c68"
WOOD_DARK = "#9c6e47"
PLATE = "#e7dfc7"
PLATE_RIM = "#cfc5a8"
PEACH = "#f2c6a3"
HAIR = "#9b6a45"
HAT = "#e6edf1"
JACKET = "#bdd7e3"
SCARF = "#86c46e"
STEAM = "#dbe6ea"
SKIN = "#d39a5e"
SKIN_DARK = "#8f5a36"
FLESH = "#f3d58e"
BUTTER = "#f8e47a"
EMBER = "#ff9a3c"
PEPPER = "#e4463a"
PEPPER_IN = "#ff8a6a"
SEED = "#f7e3a8"
SEARED = "#b8402e"
STALK = "#7cc35a"
BASALT = "#77737f"
BASALT_DARK = "#4f4b57"
BRASS = "#d9ad55"
COALS = "#e9672c"
GRATE = "#33303a"
LAVA = "#ff7a2a"
LAVA_DIM = "#c4542a"
EMBER_BODY = "#ef6a3a"
EMBER_BELLY = "#ffc070"
EMBER_SPOT = "#ffd36a"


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


def flame(x, y, h, outer_c=FLAME, inner_c=FLAME_IN):
    k = h / 96
    outer = path("M0 0 C-26 0 -34 -26 -20 -50 C-16 -36 -6 -36 -6 -48 C-6 -70 8 -84 14 -96 "
                 "C16 -74 34 -64 30 -38 C36 -44 38 -50 36 -56 C50 -34 40 0 0 0 Z", outer_c, 9 / k)
    inner = path("M2 -4 C-12 -4 -16 -18 -8 -32 C-4 -24 2 -26 4 -36 C14 -24 18 -6 2 -4 Z", inner_c, 6 / k)
    return at(outer + inner, x, y, k)


def potato(forged=False):
    if not forged:
        b = path("M-96 6 C-100 -40 -52 -66 4 -64 C62 -62 100 -36 96 8 C92 48 46 66 -6 64 C-58 62 -92 44 -96 6 Z", SKIN)
        for x, y in ((-46, -18), (20, -34), (52, 14), (-14, 26)):
            b += ellipse(x, y, 8, 5, SKIN_DARK, 4)
        b += line("M-70 -26 C-56 -44 -30 -54 -6 -54", "#f0c38a", 8)
        g = ellipse(0, 0, 140, 100, "url(#glow-fire)", 0, "none")
        c = rays(0, 0, 112, 132, (-150, -120, -60, -30), EMBER, 6)
        return Obj(glow=g, body=b, chalk=c)
    b = path("M-100 10 C-104 -30 -60 -52 -2 -50 C60 -48 104 -28 100 12 C96 50 48 68 -4 66 C-58 64 -96 46 -100 10 Z", SKIN_DARK)
    b += line("M-78 30 L-60 18 M-40 44 L-20 30 M30 44 L50 30 M64 28 L80 16", "#3a2a26", 7)
    b += path("M-74 -6 C-60 -40 60 -40 74 -6 C50 10 -50 10 -74 -6 Z", FLESH)
    b += path("M-22 -38 L18 -44 L26 -14 L-14 -8 Z", BUTTER, 6)
    b += line("M-50 -12 C-30 -2 30 -2 50 -12", "#fff3c4", 6)
    c = line("M-30 -70 C-44 -90 -18 -100 -30 -122 M16 -72 C2 -90 30 -102 16 -124", STEAM, 7)
    g = ellipse(0, -10, 150, 110, "url(#glow-fire)", 0, "none")
    return Obj(glow=g, body=b, chalk=c)


def pepper(form="raw"):
    if form == "raw":
        b = tube("M-104 -14 C-120 -30 -118 -52 -100 -62", STALK, 12)
        b += path("M-112 -18 C-110 -2 -96 4 -84 0 C-50 -10 -10 -6 30 6 C70 18 104 22 122 6 "
                  "C130 -2 120 -12 108 -10 C80 -6 50 -28 10 -40 C-30 -52 -80 -50 -112 -18 Z", PEPPER)
        b += path("M-118 -26 C-106 -40 -86 -40 -80 -28 C-86 -14 -106 -10 -118 -26 Z", STALK, 7)
        b += line("M-60 -34 C-30 -38 0 -32 30 -20", "#ff9a7e", 8)
        g = ellipse(0, -10, 150, 80, "url(#glow-red)", 0, "none")
        return Obj(glow=g, body=b)
    if form == "chopped":
        b = ""
        for x, y, r in ((-62, 4, 36), (0, -6, 40), (62, 6, 34)):
            b += circle(x, y, r, PEPPER, 8)
            b += circle(x, y, r * 0.55, PEPPER_IN, 5)
            b += circle(x - r * 0.15, y - r * 0.1, 4, SEED, 0, "none") + circle(x + r * 0.18, y + r * 0.08, 4, SEED, 0, "none")
        return Obj(body=b)
    b = ""
    for i, (x, y, r) in enumerate(((-70, -10, -14), (0, -2, 6), (70, -12, 18))):
        strip = path("M-46 -12 C-20 -22 20 -22 46 -12 C50 0 46 12 40 14 C14 6 -14 6 -40 14 C-48 8 -50 0 -46 -12 Z", SEARED, 7)
        strip += line("M-26 -14 L-30 10 M-4 -16 L-8 8 M18 -16 L14 10", "#3a1d18", 6)
        b += at(strip, x, y, 1, r)
    c = rays(0, -6, 100, 124, (-150, -110, -70, -30), EMBER, 6)
    g = ellipse(0, -6, 150, 80, "url(#glow-fire)", 0, "none")
    return Obj(glow=g, body=b, chalk=c)


def forge(fire=True):
    b = path("M-120 -10 L120 -10 L104 76 L-104 76 Z", BASALT)
    b += line("M-112 22 L112 22 M-60 22 L-56 76 M60 22 L56 76 M0 -10 L0 22", BASALT_DARK, 6)
    b += path("M-150 0 L-120 0 L-120 24 L-150 24 Z", BRASS, 7) + path("M150 0 L120 0 L120 24 L150 24 Z", BRASS, 7)
    b += ellipse(0, -12, 124, 30, BASALT_DARK)
    b += ellipse(0, -14, 102, 20, COALS)
    for x, y in ((-60, -14), (-20, -20), (24, -10), (60, -16)):
        b += circle(x, y, 9, EMBER, 4)
    b += line("M-96 -26 L96 -26 M-90 -14 L90 -14 M-70 -36 L-70 2 M-24 -38 L-24 4 M24 -38 L24 4 M70 -36 L70 2", GRATE, 6)
    c = ""
    if fire:
        b = flame(-70, -18, 60) + flame(70, -18, 56) + b
    g = ellipse(0, -20, 180, 110, "url(#glow-fire)", 0, "none")
    return Obj(glow=g, body=b, chalk=c)


def board(form="raw"):
    b = path("M-120 -34 L116 -34 L134 30 L-138 30 Z", WOOD)
    b += path("M-138 30 L134 30 L134 54 L-138 54 Z", WOOD_DARK)
    b += line("M-104 -14 L-50 -14 M-36 16 L40 16 M60 -20 L100 -20", "#e3bd90", 6)
    b += pepper("chopped").at(-6, -6, 0.9).layers["body"]
    knife = path("M-6 0 L118 -6 C126 -6 128 6 120 14 C84 30 30 26 -6 22 Z", "#d7dce4")
    knife += line("M8 6 L106 2", "#f4f6fa", 6)
    knife += path("M-80 -2 L-6 -4 L-6 24 L-80 22 C-90 20 -90 0 -80 -2 Z", "#8a5d3b")
    b += at(knife, 140, -58, 0.84, -40, flip=True)
    c = line("M158 -142 L170 -162 M186 -118 L208 -126 M130 -152 L128 -174", CHALK, 6)
    return Obj(body=b, chalk=c)


def plate(*items):
    b = ellipse(0, 30, 150, 54, PLATE)
    b += ellipse(0, 26, 116, 36, "none", 5, PLATE_RIM)
    o = Obj(body=b)
    for item in items:
        for k, v in item.layers.items():
            o.layers[k] += v
    return o


def vent(erupting=False):
    b = ellipse(0, 20, 120, 46, BASALT)
    b += ellipse(0, 16, 92, 32, LAVA if erupting else LAVA_DIM)
    b += line("M-80 16 L80 16 M-64 -2 L64 -2 M-64 34 L64 34 M-40 -10 L-40 44 M0 -14 L0 48 M40 -10 L40 44", GRATE, 7)
    g = ellipse(0, 10, 150, 90, "url(#glow-fire)", 0, "none")
    c = ""
    if erupting:
        b = (path("M-60 10 C-70 -60 -40 -150 -10 -200 C-4 -150 4 -150 10 -200 C40 -150 70 -60 60 10 Z", LAVA)
             + path("M-30 6 C-36 -50 -16 -110 0 -150 C16 -110 36 -50 30 6 Z", FLAME_IN, 7) + b)
        for x, y, r in ((-90, -150, 16), (84, -120, 14), (-60, -220, 12), (54, -210, 13), (0, -250, 11)):
            b += circle(x, y, r, LAVA, 6)
        g = ellipse(0, -80, 200, 200, "url(#glow-fire)", 0, "none")
    else:
        c = line("M-40 -18 C-52 -34 -30 -44 -42 -60 M30 -18 C18 -34 40 -44 28 -60", "#9a8f8a", 6)
    return Obj(glow=g, body=b, chalk=c)


def conveyor(burning=False):
    b = ""
    lava = "M-180 60 C-150 44 -120 76 -90 60 C-60 44 -30 76 0 60 C30 44 60 76 90 60 C120 44 150 76 180 60 L180 110 L-180 110 Z"
    b += path(lava, LAVA)
    b += path("M-170 -20 L170 -20 L170 24 L-170 24 Z", IRON)
    for x in range(-150, 170, 50):
        b += circle(x, 2, 14, "#6d6b78", 6)
    b += line("M-150 -32 L-110 -32 M-60 -32 L-20 -32 M30 -32 L70 -32", CHALK, 5)
    g = ellipse(0, 80, 220, 80, "url(#glow-fire)", 0, "none")
    if burning:
        b += flame(-120, 70, 90) + flame(-10, 70, 120) + flame(110, 70, 96)
        g = ellipse(0, 30, 240, 140, "url(#glow-fire)", 0, "none")
    return Obj(glow=g, body=b, chalk=arrow(-40, -60, 40, -60, 0, head=20, sw=6).layers["chalk"])


def salamander(pose="run"):
    b = ""
    tail = "M-80 10 C-130 20 -160 -10 -190 -30 C-200 -36 -210 -30 -214 -22"
    b += tube(tail, EMBER_BODY, 22)
    legs = ((-50, 30, 30), (-20, 36, -20), (40, 30, 24), (70, 34, -26)) if pose == "run" else ((-50, 34, 0), (-20, 36, 0), (40, 34, 0), (70, 34, 0))
    for x, y, r in legs:
        b += at(path("M-8 0 L8 0 L10 30 L-10 30 Z", EMBER_BODY, 7) + ellipse(0, 32, 16, 7, EMBER_BODY, 6), x, y, 1, r)
    b += path("M-96 10 C-90 -30 -30 -44 30 -40 C80 -36 104 -16 106 10 C90 34 -60 40 -96 10 Z", EMBER_BODY)
    b += line("M-70 20 C-30 32 40 32 86 18", EMBER_BELLY, 9)
    for x in (-60, -20, 20, 60):
        b += circle(x, -22, 8, EMBER_SPOT, 4)
    b += path("M90 -30 C110 -60 160 -60 180 -34 C196 -14 186 10 160 14 C130 18 100 10 90 -30 Z", EMBER_BODY)
    b += circle(146, -34, 12, "#ffffff", 5) + circle(150, -34, 5, INK, 0, "none")
    b += line("M162 0 C172 4 182 2 188 -4", INK, 5)
    b += flame(-40, -38, 52) + flame(10, -42, 62) + flame(60, -40, 52)
    g = ellipse(0, -10, 230, 110, "url(#glow-fire)", 0, "none")
    return Obj(glow=g, body=b)


def den():
    hole = "M-60 90 L-60 20 C-60 -14 -32 -40 0 -40 C32 -40 60 -14 60 20 L60 90 Z"
    b = path("M-120 90 L-116 0 C-110 -70 -60 -110 0 -110 C60 -110 110 -70 116 0 L120 90 Z", BASALT)
    b += path(hole, "#140c0a")
    b += line("M-116 30 L-60 30 M-112 -20 L-58 -10 M116 30 L60 30 M112 -20 L58 -10 M-40 -96 L-30 -40 M40 -96 L30 -40", BASALT_DARK, 6)
    b += ellipse(0, 70, 50, 14, LAVA_DIM, 5)
    b += ellipse(-20, 30, 10, 8, EMBER, 4) + ellipse(20, 30, 10, 8, EMBER, 4)
    g = ellipse(0, 40, 90, 60, "url(#glow-fire)", 0, "none")
    return Obj(glow=g, body=b)


def hot_feet(x, y):
    b = flame(x - 40, y, 70) + flame(x + 36, y, 64)
    c = line(f"M{x - 200} {y - 120} L{x - 120} {y - 120} M{x - 220} {y - 70} L{x - 120} {y - 70} M{x - 200} {y - 20} L{x - 120} {y - 20}", CHALK, 8)
    return Obj(body=b, chalk=c, glow=ellipse(x, y - 20, 120, 60, "url(#glow-fire)", 0, "none"))


def shove_lines(x, y):
    return Obj(chalk=line(f"M{x} {y - 40} L{x + 60} {y - 50} M{x} {y} L{x + 70} {y} M{x} {y + 40} L{x + 60} {y + 50}", CHALK, 7))


def jacket_picture():
    p = Picture("howto-jacket", 13)
    p.add(potato().at(200, 420, 1.1))
    p.add(arrow(330, 430, 450, 430, -24))
    p.add(forge().at(630, 470, 1.05))
    p.add(potato(True).at(630, 360, 0.62))
    p.add(arrow(820, 430, 920, 430, -24))
    p.add(plate(potato(True).at(0, -14, 0.78)).at(1080, 430, 1.0))
    p.add(burst(1080, 430, 176, 136, n=14, start=-90, skip=(180,)))
    return p


def platter_picture():
    p = Picture("howto-platter", 29)
    p.add(pepper().at(150, 280, 0.8))
    p.add(arrow(250, 290, 300, 290, -10, head=22))
    p.add(board().at(420, 300, 0.66))
    p.add(arrow(530, 290, 585, 290, -10, head=22))
    p.add(forge().at(690, 300, 0.62))
    p.add(pepper("forged").at(690, 236, 0.5))
    p.add(potato().at(150, 560, 0.72))
    p.add(arrow(250, 560, 585, 560, 14))
    p.add(forge().at(690, 570, 0.62))
    p.add(potato(True).at(690, 506, 0.42))
    p.add(arrow(800, 300, 900, 380, -24))
    p.add(arrow(800, 556, 900, 480, 24))
    p.add(plate(potato(True).at(-50, -8, 0.6), pepper("forged").at(56, -4, 0.62)).at(1084, 430, 1.0))
    p.add(burst(1084, 430, 176, 136, n=14, start=-90, skip=(180, 154, 206)))
    return p


def lava_picture():
    p = Picture("howto-lava", 41)
    p.add(vent().at(150, 560, 0.8))
    p.add(stopwatch().at(150, 330, 0.8))
    p.add(arrow(250, 530, 340, 530, -12))
    p.add(vent(True).at(470, 560, 0.8))
    p.add(chef().at(640, 440, 0.62))
    p.add(shove_lines(700, 420))
    p.add(Obj(chalk=letters("!", 610, 280, 56, YELLOW, 10)))
    p.add(conveyor().at(1010, 270, 0.78))
    p.add(arrow(1010, 340, 1010, 410, 0))
    p.add(conveyor(True).at(1010, 540, 0.78))
    p.add(chef().at(1180, 470, 0.42))
    p.add(shove_lines(1225, 470))
    return p


def ember_picture():
    p = Picture("howto-ember", 59)
    p.add(den().at(170, 500, 0.9))
    p.add(arrow(290, 470, 390, 470, -16))
    p.add(salamander().at(560, 470, 0.76))
    p.add(arrow(720, 470, 800, 470, -16))
    p.add(chef().at(1000, 410, 0.7))
    p.add(hot_feet(1000, 560))
    p.add(Obj(chalk=letters("!", 1150, 260, 56, YELLOW, 10)))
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
    for p in (jacket_picture(), platter_picture(), lava_picture(), ember_picture()):
        render(p, preview_dir)


if __name__ == "__main__":
    main()
