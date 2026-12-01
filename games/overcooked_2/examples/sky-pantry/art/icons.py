"""Sky Pantry icons. Run: python3 icons.py (writes the .svg and 256 px .png icons next to it with magick)."""

import os
import subprocess

here = os.path.dirname(os.path.abspath(__file__))
INK = "#1b1a22"


def svg(body, size=256):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 256 256">'
            f'<defs>'
            f'<linearGradient id="tr" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2f5f86"/>'
            f'<stop offset="0.4" stop-color="#6fa7c8"/><stop offset="0.52" stop-color="#ee8fa0"/>'
            f'<stop offset="0.7" stop-color="#d9e6ee"/><stop offset="1" stop-color="#ffffff"/></linearGradient>'
            f'<radialGradient id="be" cx="0.4" cy="0.35" r="0.7"><stop offset="0" stop-color="#ffe08a"/>'
            f'<stop offset="0.6" stop-color="#f6a13a"/><stop offset="1" stop-color="#d9741e"/></radialGradient>'
            f'<linearGradient id="sm" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#eab062"/>'
            f'<stop offset="1" stop-color="#b86a2c"/></linearGradient>'
            f'<linearGradient id="br" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe39a"/>'
            f'<stop offset="0.5" stop-color="#d9a446"/><stop offset="1" stop-color="#8a5a1c"/></linearGradient>'
            f'<linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#5fb4ef"/>'
            f'<stop offset="1" stop-color="#bfe6ff"/></linearGradient>'
            f'</defs>{body}</svg>')


def trout_shape(x, y, s=1.0, fill="url(#tr)"):
    return (f'<g transform="translate({x} {y}) scale({s})">'
            f'<path d="M-92 0 L-128 -38 L-118 0 L-128 38 Z" fill="#7fa9c8" stroke="{INK}" stroke-width="7" stroke-linejoin="round"/>'
            f'<path d="M-20 -40 L18 -62 L28 -38 Z" fill="#7fa9c8" stroke="{INK}" stroke-width="7" stroke-linejoin="round"/>'
            f'<path d="M-100 0 C-60 -52 50 -58 104 -8 C110 -2 110 4 104 8 C50 56 -60 52 -100 0 Z" fill="{fill}" '
            f'stroke="{INK}" stroke-width="8" stroke-linejoin="round"/>'
            f'<path d="M-80 4 C-30 12 40 10 96 2" fill="none" stroke="#f07a90" stroke-width="7" stroke-linecap="round" opacity="0.8"/>'
            f'<circle cx="70" cy="-12" r="9" fill="#ffffff" stroke="{INK}" stroke-width="5"/><circle cx="72" cy="-12" r="4" fill="{INK}"/>'
            f'<path d="M48 -24 C56 -8 56 8 48 24" fill="none" stroke="{INK}" stroke-width="5" stroke-linecap="round" opacity="0.6"/>'
            f'</g>')


def berry(x, y, r):
    dots = "".join(f'<circle cx="{x + dx * r}" cy="{y + dy * r}" r="{r * 0.34}" fill="url(#be)" stroke="#b9601a" stroke-width="2.5"/>'
                   for dx, dy in [(-0.45, -0.4), (0.0, -0.55), (0.45, -0.4), (-0.6, 0.05), (0.0, 0.0), (0.6, 0.05),
                                  (-0.4, 0.45), (0.0, 0.58), (0.4, 0.45)])
    return (f'<circle cx="{x}" cy="{y}" r="{r}" fill="#e98a2c" stroke="{INK}" stroke-width="8"/>{dots}'
            f'<circle cx="{x - r * 0.35}" cy="{y - r * 0.4}" r="{r * 0.16}" fill="#fff6c8" opacity="0.9"/>')


def cloudberry_shape(x, y, s=1.0):
    leaves = "".join(f'<path d="M0 0 L{-14} -48 L0 -66 L14 -48 Z" fill="#6fae3e" stroke="{INK}" stroke-width="6" '
                     f'stroke-linejoin="round" transform="rotate({a})"/>' for a in (-60, -20, 20, 60))
    return (f'<g transform="translate({x} {y}) scale({s})">'
            f'<g transform="translate(0 -30)">{leaves}</g>'
            f'{berry(-46, 18, 46)}{berry(48, 22, 42)}{berry(0, -18, 48)}'
            f'<path d="M0 -66 C4 -86 14 -98 26 -106" fill="none" stroke="#3d7a2a" stroke-width="9" stroke-linecap="round"/>'
            f'</g>')


def plate(x, y, rx=108, ry=50):
    return (f'<ellipse cx="{x}" cy="{y}" rx="{rx}" ry="{ry}" fill="#f2ecdc" stroke="{INK}" stroke-width="8"/>'
            f'<ellipse cx="{x}" cy="{y - 4}" rx="{rx * 0.7}" ry="{ry * 0.62}" fill="#e2d9c2"/>')


def fillet(x, y, s, rot, fill="url(#sm)", stripes=True):
    st = ""
    if stripes:
        st = "".join(f'<path d="M{dx} -22 L{dx + 12} 22" stroke="#6a3416" stroke-width="7" stroke-linecap="round"/>'
                     for dx in (-40, -14, 12, 38))
    return (f'<g transform="translate({x} {y}) rotate({rot}) scale({s})">'
            f'<path d="M-62 0 C-50 -28 40 -32 64 -6 C70 0 66 10 60 14 C30 34 -50 30 -62 0 Z" fill="{fill}" stroke="{INK}" '
            f'stroke-width="8" stroke-linejoin="round"/>{st}</g>')


def smokebox_icon():
    body = ('<rect x="118" y="20" width="30" height="80" rx="6" fill="url(#br)" stroke="#1b1a22" stroke-width="7"/>'
            '<path d="M150 40 C170 20 160 4 186 -4" fill="none" stroke="#c9d3dc" stroke-width="16" stroke-linecap="round" opacity="0.9"/>'
            '<path d="M40 100 L216 100 L206 214 C206 228 50 228 50 214 Z" fill="url(#br)" stroke="#1b1a22" stroke-width="8" stroke-linejoin="round"/>'
            '<ellipse cx="128" cy="100" rx="88" ry="20" fill="#3a3540" stroke="#1b1a22" stroke-width="8"/>'
            '<path d="M58 100 L198 100 M70 92 L186 108 M70 108 L186 92" stroke="#7d7684" stroke-width="5"/>'
            '<rect x="92" y="138" width="72" height="50" rx="8" fill="#c97a3c" stroke="#1b1a22" stroke-width="7"/>'
            '<circle cx="128" cy="163" r="16" fill="#ffb13a" stroke="#1b1a22" stroke-width="6"/>'
            '<circle cx="128" cy="163" r="7" fill="#fff3a0"/>')
    return svg(body)


def icons():
    out = {
        "trout": svg(trout_shape(136, 132, 0.95)),
        "cloudberry": svg(cloudberry_shape(128, 150, 1.05)),
        "smokebox": smokebox_icon(),
        "smoked-trout": svg(plate(128, 170) + fillet(110, 146, 1.0, -8) + fillet(150, 158, 0.9, 10)
                            + '<path d="M96 96 C86 76 104 64 94 40 M150 92 C140 72 158 60 148 36" fill="none" stroke="#c9d3dc" stroke-width="10" stroke-linecap="round"/>'),
        "trout-cloudberry": svg(plate(128, 176) + fillet(100, 150, 0.95, -10) + berry(176, 140, 30) + berry(150, 170, 26)
                                + berry(196, 172, 24)),
        "icon": svg('<circle cx="128" cy="128" r="120" fill="url(#sky)" stroke="#1b1a22" stroke-width="8"/>'
                    '<ellipse cx="70" cy="196" rx="70" ry="26" fill="#ffffff" opacity="0.9"/>'
                    '<ellipse cx="190" cy="206" rx="64" ry="22" fill="#ffffff" opacity="0.9"/>'
                    + trout_shape(120, 118, 0.7) + cloudberry_shape(186, 168, 0.45)),
    }
    for name, text in out.items():
        p = os.path.join(here, name + ".svg")
        with open(p, "w") as f:
            f.write(text)
        subprocess.run(["magick", "-background", "none", p, "-resize", "256x256", "PNG32:" + os.path.join(here, name + ".png")], check=True)
        print(name)


if __name__ == "__main__":
    icons()
