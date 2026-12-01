"""Clockwork Works textures. Run: python3 textures.py (writes atlas/fx/floor/wall/block .svg and .png with magick)."""

import math
import os
import random
import subprocess

here = os.path.dirname(os.path.abspath(__file__))


def render(name, svg):
    path = os.path.join(here, name + ".svg")
    with open(path, "w") as f:
        f.write(svg)
    subprocess.run(["magick", "-background", "none", path, "PNG32:" + os.path.join(here, name + ".png")], check=True)


def clock_face(cx, cy, r):
    s = []
    s.append(f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#face)"/>')
    s.append(f'<circle cx="{cx}" cy="{cy}" r="{r * 0.97}" fill="none" stroke="#7a4a12" stroke-width="{r * 0.03}"/>')
    s.append(f'<circle cx="{cx}" cy="{cy}" r="{r * 0.62}" fill="none" stroke="#c89838" stroke-width="{r * 0.02}"/>')
    for k in range(60):
        a = 2 * math.pi * k / 60
        r0 = r * (0.86 if k % 5 == 0 else 0.9)
        r1 = r * 0.94
        w = r * (0.022 if k % 5 == 0 else 0.008)
        s.append(f'<line x1="{cx + r0 * math.sin(a):.1f}" y1="{cy - r0 * math.cos(a):.1f}" x2="{cx + r1 * math.sin(a):.1f}" '
                 f'y2="{cy - r1 * math.cos(a):.1f}" stroke="#2a1a0c" stroke-width="{w:.1f}"/>')
    numerals = ["XII", "I", "II", "III", "IIII", "V", "VI", "VII", "VIII", "IX", "X", "XI"]
    for k, n in enumerate(numerals):
        a = 2 * math.pi * k / 12
        rr = r * 0.74
        x, y = cx + rr * math.sin(a), cy - rr * math.cos(a)
        s.append(f'<text x="{x:.1f}" y="{y:.1f}" font-family="DejaVu Serif" font-weight="bold" font-size="{r * 0.15:.1f}" '
                 f'fill="#2a1a0c" text-anchor="middle" dominant-baseline="central" '
                 f'transform="rotate({360 * k / 12:.1f} {x:.1f} {y:.1f})">{n}</text>')
    for k in range(12):
        a = 2 * math.pi * (k + 0.5) / 12
        rr = r * 0.5
        s.append(f'<circle cx="{cx + rr * math.sin(a):.1f}" cy="{cy - rr * math.cos(a):.1f}" r="{r * 0.025:.1f}" fill="#c89838"/>')
    s.append(f'<circle cx="{cx}" cy="{cy}" r="{r * 0.2}" fill="none" stroke="#c89838" stroke-width="{r * 0.015}"/>')
    return "\n".join(s)


def atlas():
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
<defs>
  <radialGradient id="face" cx="0.5" cy="0.45" r="0.6"><stop offset="0" stop-color="#fffbef"/><stop offset="0.8" stop-color="#f6ead0"/><stop offset="1" stop-color="#e4d1a8"/></radialGradient>
  <linearGradient id="brass" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#8a5a12"/><stop offset="0.35" stop-color="#d4a23a"/><stop offset="0.6" stop-color="#ffe08a"/><stop offset="1" stop-color="#c08a26"/></linearGradient>
  <linearGradient id="brassdark" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#4f3208"/><stop offset="1" stop-color="#9a6a1a"/></linearGradient>
  <linearGradient id="wood" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#4a2512"/><stop offset="0.3" stop-color="#6e3a1c"/><stop offset="0.55" stop-color="#5c3018"/><stop offset="0.8" stop-color="#7a4424"/><stop offset="1" stop-color="#4a2512"/></linearGradient>
  <linearGradient id="woodlight" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#b57a45"/><stop offset="0.5" stop-color="#d49b5f"/><stop offset="1" stop-color="#b57a45"/></linearGradient>
  <linearGradient id="feather" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#8a4a22"/><stop offset="0.5" stop-color="#b86a32"/><stop offset="1" stop-color="#6a3416"/></linearGradient>
  <linearGradient id="beak" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#f6b21c"/><stop offset="1" stop-color="#ffd860"/></linearGradient>
  <radialGradient id="bob" cx="0.5" cy="0.5" r="0.55"><stop offset="0" stop-color="#fff2b0"/><stop offset="0.5" stop-color="#e8b84a"/><stop offset="1" stop-color="#8a5a12"/></radialGradient>
  <linearGradient id="iron" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#24242a"/><stop offset="1" stop-color="#55555f"/></linearGradient>
  <linearGradient id="green" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#1f5a3a"/><stop offset="1" stop-color="#3f8a5a"/></linearGradient>
</defs>
<rect x="0" y="0" width="256" height="256" fill="#c08a26"/>
{clock_face(128, 128, 124)}
<rect x="256" y="0" width="128" height="128" fill="url(#brass)"/>
<rect x="384" y="0" width="128" height="128" fill="url(#brassdark)"/>
<rect x="256" y="128" width="128" height="128" fill="url(#wood)"/>
<rect x="384" y="128" width="128" height="128" fill="url(#woodlight)"/>
<rect x="0" y="256" width="128" height="128" fill="url(#feather)"/>
<g stroke="#4a2410" stroke-width="3" fill="none" opacity="0.7">
  <path d="M8 290 Q32 280 56 290 Q80 300 104 290"/><path d="M8 320 Q32 310 56 320 Q80 330 104 320"/><path d="M8 350 Q32 340 56 350 Q80 360 104 350"/>
</g>
<rect x="128" y="256" width="128" height="128" fill="#f2e2c2"/>
<g stroke="#8a5a32" stroke-width="4" opacity="0.8"><line x1="136" y1="276" x2="248" y2="276"/><line x1="136" y1="300" x2="248" y2="300"/><line x1="136" y1="324" x2="248" y2="324"/><line x1="136" y1="348" x2="248" y2="348"/><line x1="136" y1="372" x2="248" y2="372"/></g>
<rect x="256" y="256" width="128" height="128" fill="url(#beak)"/>
<rect x="384" y="256" width="128" height="128" fill="#b8322a"/>
<g stroke="#7a1a14" stroke-width="5"><line x1="384" y1="288" x2="512" y2="288"/><line x1="384" y1="320" x2="512" y2="320"/><line x1="384" y1="352" x2="512" y2="352"/></g>
<rect x="0" y="384" width="128" height="128" fill="url(#iron)"/>
<rect x="128" y="384" width="128" height="128" fill="url(#green)"/>
<rect x="256" y="384" width="128" height="128" fill="url(#bob)"/>
<g stroke="#8a5a12" stroke-width="3" opacity="0.8">{"".join(f'<line x1="320" y1="448" x2="{320 + 60 * math.cos(2 * math.pi * k / 16):.1f}" y2="{448 + 60 * math.sin(2 * math.pi * k / 16):.1f}"/>' for k in range(16))}</g>
<circle cx="320" cy="448" r="18" fill="#fff2b0" stroke="#8a5a12" stroke-width="4"/>
<rect x="384" y="384" width="128" height="128" fill="#140c08"/>
<circle cx="430" cy="430" r="16" fill="#ffffff"/>
</svg>
'''


def fx():
    return '''<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
<defs>
  <radialGradient id="glow"><stop offset="0" stop-color="#fff" stop-opacity="1"/><stop offset="0.4" stop-color="#fff" stop-opacity="0.45"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
  <radialGradient id="mote"><stop offset="0" stop-color="#fff" stop-opacity="0.95"/><stop offset="0.5" stop-color="#fff" stop-opacity="0.5"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
  <linearGradient id="lane" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="0"/><stop offset="0.25" stop-color="#fff" stop-opacity="0.7"/><stop offset="0.5" stop-color="#fff" stop-opacity="0.95"/><stop offset="0.75" stop-color="#fff" stop-opacity="0.7"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>
</defs>
<rect x="0" y="0" width="128" height="128" fill="url(#glow)"/>
<rect x="128" y="0" width="128" height="128" fill="url(#mote)"/>
<rect x="0" y="128" width="256" height="128" fill="url(#lane)"/>
<g fill="#fff" fill-opacity="1">
  <path d="M40 160 L80 192 L40 224 L56 224 L96 192 L56 160 Z"/>
  <path d="M150 160 L190 192 L150 224 L166 224 L206 192 L166 160 Z"/>
</g>
</svg>
'''


def floor():
    rnd = random.Random(7)
    s = ['<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">',
         '<rect width="512" height="512" fill="#7a4a24"/>']
    w, l = 32, 128
    tones = ["#b8793c", "#c98a48", "#a86a32", "#d29654", "#b2743a", "#c2843f"]
    for row in range(-4, 12):
        for col in range(-2, 10):
            x0 = col * 2 * w + row * w
            y0 = row * w * 2 - col * 0
            for k, (dx, dy, ww, hh) in enumerate([(0, 0, l, w), (l - w, w, w, l)]):
                c = rnd.choice(tones)
                x, y = (x0 + dx) % 1024 - 256, (y0 + dy) % 1024 - 256
                s.append(f'<rect x="{x}" y="{y}" width="{ww}" height="{hh}" fill="{c}" stroke="#5a3218" stroke-width="3"/>')
    for k in range(260):
        x, y = rnd.uniform(0, 512), rnd.uniform(0, 512)
        s.append(f'<line x1="{x:.0f}" y1="{y:.0f}" x2="{x + rnd.uniform(8, 30):.0f}" y2="{y:.0f}" stroke="#7a4a24" stroke-opacity="0.35" stroke-width="1.5"/>')
    s.append('</svg>')
    return "\n".join(s)


def wall():
    rnd = random.Random(3)
    s = ['<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">',
         '<defs><linearGradient id="p" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#5a2e16"/><stop offset="0.5" stop-color="#7a4222"/><stop offset="1" stop-color="#5a2e16"/></linearGradient></defs>',
         '<rect width="512" height="512" fill="#3e200f"/>']
    for col in range(4):
        x = col * 128
        s.append(f'<rect x="{x + 10}" y="12" width="108" height="300" rx="6" fill="url(#p)" stroke="#2a1408" stroke-width="5"/>')
        s.append(f'<rect x="{x + 24}" y="28" width="80" height="268" rx="4" fill="none" stroke="#c89838" stroke-width="3" stroke-opacity="0.8"/>')
        s.append(f'<rect x="{x + 10}" y="336" width="108" height="164" rx="6" fill="url(#p)" stroke="#2a1408" stroke-width="5"/>')
        s.append(f'<rect x="{x + 24}" y="352" width="80" height="132" rx="4" fill="none" stroke="#c89838" stroke-width="3" stroke-opacity="0.8"/>')
        for k in range(14):
            yy = rnd.uniform(20, 490)
            s.append(f'<line x1="{x + 16}" y1="{yy:.0f}" x2="{x + 112}" y2="{yy + rnd.uniform(-4, 4):.0f}" stroke="#2a1408" stroke-opacity="0.25" stroke-width="1.5"/>')
    s.append('<rect x="0" y="316" width="512" height="16" fill="#c89838"/>')
    s.append('<rect x="0" y="320" width="512" height="4" fill="#ffe08a" fill-opacity="0.7"/>')
    s.append('</svg>')
    return "\n".join(s)


def block():
    rnd = random.Random(11)
    s = ['<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">',
         '<rect width="512" height="512" fill="#8a5a3a"/>']
    tones = ["#c98a5a", "#b8764a", "#d49a68", "#bf8050", "#a86a42"]
    for row in range(8):
        off = 0 if row % 2 == 0 else 64
        for col in range(-1, 5):
            x = col * 128 + off
            c = rnd.choice(tones)
            s.append(f'<rect x="{x + 3}" y="{row * 64 + 3}" width="122" height="58" rx="5" fill="{c}"/>')
    s.append('</svg>')
    return "\n".join(s)


if __name__ == "__main__":
    render("atlas", atlas())
    render("fx", fx())
    render("floor", floor())
    render("wall", wall())
    render("block", block())
