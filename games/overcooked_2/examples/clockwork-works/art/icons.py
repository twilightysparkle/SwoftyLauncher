"""Clockwork Works icons and the banner plate. Run: python3 icons.py (writes .svg and .png next to it with magick)."""

import math
import os
import subprocess

here = os.path.dirname(os.path.abspath(__file__))
INK = "#2a1608"
BRASS = "#e8b84a"


def write(name, body, w=256, h=256, scale=1):
    svg = os.path.join(here, name + ".svg")
    with open(svg, "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{w * scale}" height="{h * scale}" viewBox="0 0 {w} {h}">\n{body}\n</svg>\n')
    subprocess.run(["magick", "-background", "none", svg, "PNG32:" + os.path.join(here, name + ".png")], check=True)


def gear(cx, cy, r, teeth, fill=BRASS):
    pts = []
    n = teeth * 4
    for i in range(n):
        a = 2 * math.pi * i / n
        rr = r if (i % 4) in (1, 2) else r * 0.82
        pts.append(f"{cx + rr * math.cos(a):.1f},{cy + rr * math.sin(a):.1f}")
    return (f'<polygon points="{" ".join(pts)}" fill="{fill}" stroke="{INK}" stroke-width="8" stroke-linejoin="round"/>'
            f'<circle cx="{cx}" cy="{cy}" r="{r * 0.3:.1f}" fill="#9a6a1a" stroke="{INK}" stroke-width="6"/>')


def clock(cx, cy, r):
    return (f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="#fbf3df" stroke="{INK}" stroke-width="9"/>'
            f'<circle cx="{cx}" cy="{cy}" r="{r - 9}" fill="none" stroke="{BRASS}" stroke-width="8"/>'
            f'<line x1="{cx}" y1="{cy}" x2="{cx}" y2="{cy - r * 0.62}" stroke="{INK}" stroke-width="9" stroke-linecap="round"/>'
            f'<line x1="{cx}" y1="{cy}" x2="{cx + r * 0.42}" y2="{cy + r * 0.2}" stroke="{INK}" stroke-width="9" stroke-linecap="round"/>')


def bird(cx, cy, s):
    return (f'<g transform="translate({cx} {cy}) scale({s})" stroke="{INK}" stroke-width="8" stroke-linejoin="round">'
            '<path d="M-60 10 C-60 -30 -20 -50 10 -40 C40 -30 50 0 40 30 C20 50 -40 50 -60 10 Z" fill="#b86a32"/>'
            '<path d="M-58 0 L-100 -20 L-96 14 Z" fill="#8a4a22"/>'
            '<circle cx="30" cy="-46" r="30" fill="#b86a32"/>'
            '<path d="M56 -50 L92 -42 L56 -32 Z" fill="#f6b21c"/>'
            '<circle cx="38" cy="-52" r="6" fill="#140c08" stroke="none"/>'
            '<path d="M-20 0 C0 -10 20 -6 30 6" fill="none" stroke="#6a3416"/>'
            '</g>')


def turntable():
    return (f'<ellipse cx="128" cy="150" rx="110" ry="60" fill="#d49b5f" stroke="{INK}" stroke-width="9"/>'
            f'<ellipse cx="128" cy="150" rx="110" ry="60" fill="none" stroke="{BRASS}" stroke-width="6"/>'
            f'<g stroke="{INK}" stroke-width="7" fill="#c98a5a"><rect x="62" y="88" width="56" height="46"/><rect x="138" y="88" width="56" height="46"/>'
            '<rect x="62" y="134" width="56" height="46"/><rect x="138" y="134" width="56" height="46"/></g>'
            f'<path d="M60 60 A90 50 0 0 1 200 60" fill="none" stroke="{INK}" stroke-width="10"/>'
            f'<path d="M200 60 L182 42 M200 60 L176 70" stroke="{INK}" stroke-width="10" stroke-linecap="round"/>')


def pendulum():
    return (f'<rect x="96" y="16" width="64" height="28" rx="6" fill="#7a4222" stroke="{INK}" stroke-width="8"/>'
            f'<line x1="128" y1="40" x2="170" y2="180" stroke="{INK}" stroke-width="16" stroke-linecap="round"/>'
            f'<line x1="128" y1="40" x2="170" y2="180" stroke="{BRASS}" stroke-width="6" stroke-linecap="round"/>'
            f'<circle cx="174" cy="196" r="42" fill="{BRASS}" stroke="{INK}" stroke-width="9"/>'
            f'<circle cx="174" cy="196" r="14" fill="#fff2b0" stroke="{INK}" stroke-width="5"/>'
            f'<path d="M40 200 A120 120 0 0 0 110 236" fill="none" stroke="{INK}" stroke-width="8" stroke-dasharray="14 10"/>')


def banner():
    return ('<defs><linearGradient id="b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe08a"/>'
            '<stop offset="0.5" stop-color="#d4a23a"/><stop offset="1" stop-color="#8a5a12"/></linearGradient></defs>'
            '<rect x="8" y="8" width="1008" height="240" rx="60" fill="#3e200f" stroke="#2a1408" stroke-width="10"/>'
            '<rect x="24" y="24" width="976" height="208" rx="48" fill="none" stroke="url(#b)" stroke-width="14"/>'
            + gear(70, 128, 44, 10) + gear(954, 128, 44, 10))


if __name__ == "__main__":
    write("icon-cuckoo-clock", clock(128, 150, 92) + bird(128, 58, 0.55))
    write("icon-turntable", turntable())
    write("icon-pendulum", pendulum())
    write("icon-clock-tower", gear(90, 160, 70, 12) + gear(186, 92, 50, 9, "#c08a26") + clock(170, 180, 44))
    write("icon", f'<rect x="8" y="8" width="240" height="240" rx="40" fill="#4a2a17"/>' + gear(60, 196, 52, 10, "#c08a26") + clock(140, 128, 88) + bird(150, 40, 0.5), scale=2)
    write("banner", banner(), 1024, 256)
