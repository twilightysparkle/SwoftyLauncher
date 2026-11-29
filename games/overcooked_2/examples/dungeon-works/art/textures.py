"""Dungeon floor and wall textures. Run: python3 textures.py (writes floor.svg and wall.svg; render with magick)."""

import os
import random

here = os.path.dirname(os.path.abspath(__file__))
S = 512

GRAIN = """
  <filter id="grain" x="0" y="0" width="100%" height="100%">
    <feTurbulence type="fractalNoise" baseFrequency="{f}" numOctaves="4" seed="{seed}" stitchTiles="stitch" result="n"/>
    <feColorMatrix in="n" type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 -1.1 0.75" result="dark"/>
    <feComposite in="dark" in2="SourceGraphic" operator="in" result="speck"/>
    <feMerge><feMergeNode in="SourceGraphic"/><feMergeNode in="speck"/></feMerge>
  </filter>
  <filter id="rough" x="-5%" y="-5%" width="110%" height="110%">
    <feTurbulence type="fractalNoise" baseFrequency="0.045" numOctaves="2" seed="{seed2}" result="w"/>
    <feDisplacementMap in="SourceGraphic" in2="w" scale="7" xChannelSelector="R" yChannelSelector="G"/>
  </filter>
  <filter id="blur3"><feGaussianBlur stdDeviation="3"/></filter>
  <filter id="blur6"><feGaussianBlur stdDeviation="6"/></filter>
"""


def shade(hexc, k):
    r, g, b = int(hexc[1:3], 16), int(hexc[3:5], 16), int(hexc[5:7], 16)
    f = lambda v: max(0, min(255, int(v * k)))
    return "#%02x%02x%02x" % (f(r), f(g), f(b))


def wrap(draw, x, y, w, h):
    out = []
    for dx in (-S, 0, S):
        for dy in (-S, 0, S):
            if x + dx + w < 0 or x + dx - w > S or y + dy + h < 0 or y + dy - h > S:
                continue
            out.append(draw(x + dx, y + dy))
    return "".join(out)


def stone(x0, y0, x1, y1, fill, rng, inset):
    pts = [(x0 + inset + rng.uniform(0, 6), y0 + inset + rng.uniform(0, 6)),
           (x1 - inset - rng.uniform(0, 6), y0 + inset + rng.uniform(0, 6)),
           (x1 - inset - rng.uniform(0, 6), y1 - inset - rng.uniform(0, 6)),
           (x0 + inset + rng.uniform(0, 6), y1 - inset - rng.uniform(0, 6))]
    d = "M" + " L".join("%.1f %.1f" % p for p in pts) + " Z"
    hi = "M%.1f %.1f L%.1f %.1f L%.1f %.1f" % (pts[3] + pts[0] + pts[1])
    lo = "M%.1f %.1f L%.1f %.1f L%.1f %.1f" % (pts[1] + pts[2] + pts[3])
    return ('<path d="%s" fill="%s"/>' % (d, fill) +
            '<path d="%s" fill="none" stroke="%s" stroke-width="5" stroke-linejoin="round" opacity="0.55"/>' % (hi, shade(fill, 1.35)) +
            '<path d="%s" fill="none" stroke="%s" stroke-width="6" stroke-linejoin="round" opacity="0.7"/>' % (lo, shade(fill, 0.55)))


def floor():
    rng = random.Random(7)
    palette = ["#5a606c", "#4e535e", "#62666f", "#474c57", "#585660", "#51575f", "#666a74"]
    body = []
    rows = [0, 140, 256, 392, 512]
    for r in range(len(rows) - 1):
        y0, y1 = rows[r], rows[r + 1]
        xs = [0]
        while xs[-1] < 512:
            xs.append(min(512, xs[-1] + rng.choice([128, 150, 170, 192, 212])))
        if 512 - xs[-2] < 70:
            xs.pop(-2)
        off = rng.choice([0, 60, 100])
        for i in range(len(xs) - 1):
            a, b = xs[i] + off, xs[i + 1] + off
            fill = rng.choice(palette)
            if b <= 512:
                body.append(stone(a, y0, b, y1, fill, rng, 5))
            else:
                body.append(stone(a, y0, b, y1, fill, rng, 5))
                body.append(stone(a - 512, y0, b - 512, y1, fill, rng, 5))
    moss = []
    for i in range(16):
        r = rows[rng.randrange(1, len(rows) - 1)] if rng.random() < 0.6 else rng.uniform(0, 512)
        x, y = rng.uniform(0, 512), r if rng.random() < 0.6 else rng.uniform(0, 512)
        w, h = rng.uniform(14, 40), rng.uniform(5, 12)
        moss.append(wrap(lambda cx, cy: '<ellipse cx="%.1f" cy="%.1f" rx="%.1f" ry="%.1f" fill="#3d5230"/>' % (cx, cy, w, h), x, y, w, h))
    wet = []
    for i in range(4):
        x, y, w, h = rng.uniform(0, 512), rng.uniform(0, 512), rng.uniform(40, 80), rng.uniform(20, 40)
        wet.append(wrap(lambda cx, cy: '<ellipse cx="%.1f" cy="%.1f" rx="%.1f" ry="%.1f" fill="#1b2230" opacity="0.35"/>' % (cx, cy, w, h), x, y, w, h))
        wet.append(wrap(lambda cx, cy: '<path d="M%.1f %.1f q%.1f -6 %.1f 0" stroke="#c9d6ea" stroke-width="3" fill="none" opacity="0.35" stroke-linecap="round"/>' % (cx - w * 0.4, cy - h * 0.2, w * 0.3, w * 0.6), x, y, w, h))
    cracks = []
    for i in range(6):
        x, y = rng.uniform(0, 512), rng.uniform(0, 512)
        d = "M%.1f %.1f" % (x, y)
        for k in range(4):
            x += rng.uniform(-18, 18)
            y += rng.uniform(6, 16)
            d += " L%.1f %.1f" % (x, y)
        cracks.append('<path d="%s" stroke="#262a33" stroke-width="2" fill="none" opacity="0.8"/>' % d)
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><defs>%s</defs>' % GRAIN.format(f=0.9, seed=3, seed2=5) +
            '<rect width="512" height="512" fill="#1b1d23"/>' +
            '<g filter="url(#grain)"><g filter="url(#rough)">%s</g></g>' % "".join(body) +
            '<g filter="url(#blur3)" opacity="0.6">%s</g>' % "".join(moss) +
            '<g filter="url(#blur6)">%s</g>' % "".join(wet[0::2]) + "".join(wet[1::2]) + "".join(cracks) + '</svg>')


def wall():
    rng = random.Random(11)
    palette = ["#4b5262", "#464d5c", "#525868", "#434957", "#4e5160", "#495063"]
    body = []
    y = 0
    heights = [86, 74, 92, 80, 90, 90]
    row = 0
    for h in heights:
        off = 0 if row % 2 == 0 else rng.choice([70, 96, 120])
        xs = [0]
        while xs[-1] < 512:
            xs.append(min(512, xs[-1] + rng.choice([118, 134, 150, 170])))
        if 512 - xs[-2] < 70:
            xs.pop(-2)
        for i in range(len(xs) - 1):
            a, b = xs[i] + off, xs[i + 1] + off
            fill = rng.choice(palette)
            body.append(stone(a, y, b, y + h, fill, rng, 4))
            if b > 512:
                body.append(stone(a - 512, y, b - 512, y + h, fill, rng, 4))
        y += h
        row += 1
    streaks = []
    for i in range(7):
        x = rng.uniform(0, 512)
        w = rng.uniform(10, 26)
        top = rng.uniform(80, 300)
        streaks.append('<rect x="%.1f" y="%.1f" width="%.1f" height="%.1f" fill="url(#damp)"/>' % (x, top, w, 512 - top))
    moss = []
    for i in range(10):
        x, yy = rng.uniform(0, 512), rng.uniform(420, 512)
        w, h = rng.uniform(20, 50), rng.uniform(8, 18)
        moss.append(wrap(lambda cx, cy: '<ellipse cx="%.1f" cy="%.1f" rx="%.1f" ry="%.1f" fill="#4f6b37"/>' % (cx, cy, w, h), x, yy, w, h))
    defs = GRAIN.format(f=0.8, seed=9, seed2=13) + ('<linearGradient id="damp" x1="0" y1="0" x2="0" y2="1">'
                                                     '<stop offset="0" stop-color="#151a24" stop-opacity="0"/>'
                                                     '<stop offset="1" stop-color="#151a24" stop-opacity="0.45"/></linearGradient>'
                                                     '<linearGradient id="foot" x1="0" y1="0" x2="0" y2="1">'
                                                     '<stop offset="0.6" stop-color="#0e1118" stop-opacity="0"/>'
                                                     '<stop offset="1" stop-color="#0e1118" stop-opacity="0.5"/></linearGradient>')
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><defs>%s</defs>' % defs +
            '<rect width="512" height="512" fill="#20242d"/>' +
            '<g filter="url(#grain)"><g filter="url(#rough)">%s</g></g>' % "".join(body) +
            '<g filter="url(#blur3)">%s</g>' % "".join(streaks) +
            '<rect width="512" height="512" fill="url(#foot)"/>' +
            '<g filter="url(#blur3)" opacity="0.8">%s</g>' % "".join(moss) + '</svg>')


def block():
    rng = random.Random(23)
    body = stone(0, 0, 512, 512, "#56524c", rng, 10)
    chips = []
    for i in range(9):
        x, y = rng.choice([(rng.uniform(10, 500), rng.uniform(8, 30)), (rng.uniform(10, 500), rng.uniform(480, 504)),
                           (rng.uniform(8, 30), rng.uniform(10, 500)), (rng.uniform(480, 504), rng.uniform(10, 500))])
        r = rng.uniform(8, 22)
        chips.append('<circle cx="%.1f" cy="%.1f" r="%.1f" fill="#2b2826"/>' % (x, y, r))
    cracks = []
    for i in range(3):
        x, y = rng.uniform(60, 450), rng.uniform(60, 450)
        d = "M%.1f %.1f" % (x, y)
        for k in range(5):
            x += rng.uniform(-30, 30)
            y += rng.uniform(10, 30)
            d += " L%.1f %.1f" % (x, y)
        cracks.append('<path d="%s" stroke="#2a2724" stroke-width="4" fill="none" opacity="0.8"/>' % d)
    moss = '<g filter="url(#blur6)" opacity="0.75"><ellipse cx="120" cy="500" rx="110" ry="26" fill="#4f6b37"/><ellipse cx="400" cy="506" rx="80" ry="18" fill="#4f6b37"/></g>'
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><defs>%s</defs>' % GRAIN.format(f=0.7, seed=21, seed2=22) +
            '<rect width="512" height="512" fill="#2a2724"/>' +
            '<g filter="url(#grain)"><g filter="url(#rough)">%s%s</g></g>' % (body, "".join(chips)) +
            "".join(cracks) + moss + '</svg>')


if __name__ == "__main__":
    for name, svg in (("floor", floor()), ("wall", wall()), ("block", block())):
        with open(os.path.join(here, name + ".svg"), "w") as f:
            f.write(svg)
        print(name + ".svg")
