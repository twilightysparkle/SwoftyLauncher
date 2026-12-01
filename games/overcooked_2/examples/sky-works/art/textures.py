"""Sky Galley restyle textures. Run: python3 textures.py (writes deck/counter/envelope .svg and .png with magick)."""

import os
import random
import subprocess

here = os.path.dirname(os.path.abspath(__file__))
S = 512


def write(name, body):
    p = os.path.join(here, name + ".svg")
    with open(p, "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{S}" height="{S}" viewBox="0 0 {S} {S}">{body}</svg>')
    subprocess.run(["magick", p, "PNG24:" + os.path.join(here, name + ".png")], check=True)
    print(name)


def deck():
    r = random.Random(7)
    out = ['<rect width="512" height="512" fill="#d9b07a"/>']
    for k in range(8):
        y = k * 64
        c = ["#dcb47e", "#d2a66c", "#e2bc88", "#cfa36a"][k % 4]
        out.append(f'<rect x="0" y="{y}" width="512" height="64" fill="{c}"/>')
        for g in range(6):
            gy = y + 8 + r.random() * 48
            out.append(f'<path d="M0 {gy:.0f} C120 {gy + r.uniform(-6, 6):.0f} 300 {gy + r.uniform(-6, 6):.0f} 512 {gy:.0f}" stroke="#b8894f" stroke-width="{r.uniform(1, 3):.1f}" fill="none" opacity="0.5"/>')
        out.append(f'<rect x="0" y="{y}" width="512" height="4" fill="#6b4524"/>')
        off = r.randint(0, 400)
        out.append(f'<rect x="{off}" y="{y}" width="4" height="64" fill="#6b4524"/>')
        for nx in (off + 12, off - 14 if off > 20 else off + 200):
            out.append(f'<circle cx="{nx}" cy="{y + 20}" r="3.5" fill="#b98a3a"/><circle cx="{nx}" cy="{y + 44}" r="3.5" fill="#b98a3a"/>')
    write("deck", "".join(out))


def counter():
    r = random.Random(11)
    out = ['<rect width="512" height="512" fill="#2f5f7a"/>']
    for k in range(40):
        y = r.random() * 512
        out.append(f'<path d="M0 {y:.0f} C160 {y + r.uniform(-8, 8):.0f} 340 {y + r.uniform(-8, 8):.0f} 512 {y:.0f}" stroke="#24506a" stroke-width="{r.uniform(1, 4):.1f}" fill="none" opacity="0.7"/>')
    for k in range(4):
        y = k * 128
        out.append(f'<rect x="0" y="{y}" width="512" height="10" fill="#d9a446"/><rect x="0" y="{y + 2}" width="512" height="3" fill="#ffe7a3"/>')
    write("counter", "".join(out))


def envelope():
    out = []
    for k in range(8):
        c = "#f3ead6" if k % 2 == 0 else "#c8322c"
        out.append(f'<rect x="{k * 64}" y="0" width="64" height="512" fill="{c}"/>')
    out.append('<rect x="0" y="0" width="512" height="512" fill="none" stroke="#9a7a4a" stroke-width="2" opacity="0.4"/>')
    for k in range(8):
        out.append(f'<path d="M{k * 64} 0 L{k * 64} 512" stroke="#8a5a2a" stroke-width="3" opacity="0.5"/>')
    write("envelope", "".join(out))


if __name__ == "__main__":
    deck()
    counter()
    envelope()
