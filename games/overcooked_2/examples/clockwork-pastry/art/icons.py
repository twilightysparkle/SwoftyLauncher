"""Clockwork Pastry icons. Run: python3 icons.py (writes <name>.svg and <name>.png next to it, 256x256, with magick)."""

import os
import subprocess

here = os.path.dirname(os.path.abspath(__file__))
INK = "#2a1608"

SHADOW = '<ellipse cx="128" cy="226" rx="92" ry="12" fill="#000" opacity="0.25"/>'


def bun(cx=128, cy=170, s=1.0):
    return (
        f'<g transform="translate({cx} {cy}) scale({s})" stroke="{INK}" stroke-width="9" stroke-linejoin="round">'
        '<path d="M-96 30 C-100 -40 -50 -78 0 -78 C50 -78 100 -40 96 30 C60 44 -60 44 -96 30 Z" fill="#e0943a"/>'
        '<path d="M-70 -30 C-40 -62 40 -62 70 -30" fill="none" stroke="#f6c46e" stroke-width="12" stroke-linecap="round"/>'
        '<g stroke="#fbe9c2" stroke-width="10" stroke-linecap="round"><line x1="0" y1="-60" x2="0" y2="-24"/>'
        '<line x1="0" y1="-24" x2="30" y2="-12"/></g>'
        '<circle cx="0" cy="-24" r="7" fill="#fbe9c2" stroke="none"/>'
        '</g>'
    )


def swirl(cx=128, cy=96, s=1.0):
    return (
        f'<g transform="translate({cx} {cy}) scale({s})" stroke="{INK}" stroke-width="8" stroke-linejoin="round">'
        '<path d="M-58 22 C-70 4 -54 -14 -36 -12 C-40 -34 -14 -46 0 -36 C10 -60 44 -52 40 -26 C62 -26 70 0 56 20 C30 32 -30 32 -58 22 Z" fill="#fffaf0"/>'
        '<path d="M-10 -36 C-4 -62 14 -70 18 -76 C24 -60 20 -44 12 -34" fill="#fffaf0"/>'
        '<path d="M-36 -2 C-20 4 20 4 40 -6" fill="none" stroke="#e6dccb" stroke-width="7"/>'
        '</g>'
    )


def cherry(cx=128, cy=128, s=1.0):
    return (
        f'<g transform="translate({cx} {cy}) scale({s})" stroke="{INK}" stroke-width="9" stroke-linejoin="round">'
        '<path d="M-30 20 C-24 -30 -4 -66 20 -86" fill="none" stroke-linecap="round"/>'
        '<path d="M40 30 C34 -20 30 -60 20 -86" fill="none" stroke-linecap="round"/>'
        '<path d="M-30 20 C-24 -30 -4 -66 20 -86" fill="none" stroke="#7aa83a" stroke-width="4" stroke-linecap="round"/>'
        '<path d="M40 30 C34 -20 30 -60 20 -86" fill="none" stroke="#7aa83a" stroke-width="4" stroke-linecap="round"/>'
        '<path d="M20 -86 C40 -104 72 -100 84 -84 C60 -70 36 -72 20 -86 Z" fill="#8fc43e"/>'
        '<circle cx="-34" cy="52" r="42" fill="#d71f3a"/>'
        '<circle cx="44" cy="62" r="40" fill="#c0162f"/>'
        '</g>'
        f'<g transform="translate({cx} {cy}) scale({s})" fill="#ff9a9a"><ellipse cx="-48" cy="36" rx="10" ry="7"/>'
        '<ellipse cx="30" cy="46" rx="9" ry="6"/></g>'
    )


def jug():
    return (
        f'<g stroke="{INK}" stroke-width="9" stroke-linejoin="round">'
        '<path d="M176 92 C214 92 216 150 180 160" fill="none" stroke-width="16"/>'
        '<path d="M176 92 C214 92 216 150 180 160" fill="none" stroke="#e8b84a" stroke-width="6"/>'
        '<path d="M78 72 L178 72 L184 210 C160 222 96 222 72 210 Z" fill="#7fb0d8"/>'
        '<path d="M70 60 L186 60 L178 82 L78 82 Z" fill="#e8b84a"/>'
        '<path d="M72 150 L184 150 L184 166 L72 166 Z" fill="#e8b84a"/>'
        '<ellipse cx="128" cy="62" rx="50" ry="10" fill="#fffaf0"/>'
        '</g>'
    )


def dough():
    return (
        f'<g stroke="{INK}" stroke-width="9" stroke-linejoin="round">'
        '<path d="M34 196 C20 140 60 70 128 70 C196 70 236 140 222 196 C180 214 76 214 34 196 Z" fill="#f6e8c8"/>'
        '<path d="M70 110 C90 92 120 86 146 90" fill="none" stroke="#fffaf0" stroke-width="12" stroke-linecap="round"/>'
        '</g>'
        '<g fill="#e2cc98"><circle cx="160" cy="150" r="6"/><circle cx="96" cy="166" r="5"/><circle cx="130" cy="130" r="4"/></g>'
    )


def oven():
    return (
        f'<g stroke="{INK}" stroke-width="9" stroke-linejoin="round">'
        '<rect x="36" y="44" width="184" height="150" rx="14" fill="#7a4222"/>'
        '<circle cx="128" cy="112" r="58" fill="#fbf3df"/>'
        '<circle cx="128" cy="112" r="58" fill="none" stroke="#e8b84a" stroke-width="10"/>'
        '<line x1="128" y1="112" x2="128" y2="70" stroke-linecap="round"/>'
        '<line x1="128" y1="112" x2="156" y2="124" stroke-linecap="round"/>'
        '<path d="M44 194 L212 194 L222 222 L34 222 Z" fill="#e8b84a"/>'
        '<path d="M70 206 L186 206" stroke="#ff9a2e" stroke-width="10"/>'
        '</g>'
    )


def whisk():
    return (
        f'<g stroke="{INK}" stroke-width="9" stroke-linejoin="round" fill="none">'
        '<path d="M40 210 C60 236 196 236 216 210 L206 160 L50 160 Z" fill="#e8b84a"/>'
        '<path d="M128 40 L128 120" stroke-width="14"/>'
        '<path d="M128 120 C90 120 96 190 128 196 C160 190 166 120 128 120 Z" stroke-width="8"/>'
        '<path d="M128 120 C108 130 112 186 128 196 C144 186 148 130 128 120 Z" stroke-width="6"/>'
        '<rect x="112" y="24" width="96" height="22" rx="6" fill="#e8b84a"/>'
        '</g>'
    )


def write(name, body):
    svg = os.path.join(here, name + ".svg")
    png = os.path.join(here, name + ".png")
    with open(svg, "w") as f:
        f.write('<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">\n')
        f.write(SHADOW + "\n" + body + "\n</svg>\n")
    subprocess.run(["magick", "-background", "none", svg, "PNG32:" + png], check=True)


if __name__ == "__main__":
    write("icon-dough", dough())
    write("icon-cherry", cherry(128, 118, 1.0))
    write("icon-cream", jug())
    write("icon-clock-oven", oven())
    write("icon-whisk-stand", whisk())
    write("clock-bun", bun(128, 176, 1.0))
    write("cream-bun", bun(128, 186, 0.95) + swirl(128, 104, 1.0))
    write("cuckoo-cake", bun(128, 190, 0.95) + swirl(110, 112, 0.9) + cherry(170, 82, 0.55))
    big = '<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 256 256">\n' \
          '<rect x="8" y="8" width="240" height="240" rx="40" fill="#4a2a17"/>' \
          '<circle cx="128" cy="128" r="104" fill="#fbf3df" stroke="#e8b84a" stroke-width="12"/>' + \
          bun(128, 186, 0.8) + swirl(112, 118, 0.75) + cherry(160, 92, 0.45) + '\n</svg>\n'
    with open(os.path.join(here, "icon.svg"), "w") as f:
        f.write(big)
    subprocess.run(["magick", "-background", "none", os.path.join(here, "icon.svg"), "PNG32:" + os.path.join(here, "icon.png")], check=True)
