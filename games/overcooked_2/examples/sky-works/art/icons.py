"""Sky Works icons and banner. Run: python3 icons.py (writes .svg and .png next to it with magick)."""

import os
import subprocess

here = os.path.dirname(os.path.abspath(__file__))
INK = "#1b1a22"
DEFS = ('<defs><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#4fa6e8"/>'
        '<stop offset="1" stop-color="#bfe6ff"/></linearGradient>'
        '<linearGradient id="br" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe39a"/>'
        '<stop offset="0.5" stop-color="#d9a446"/><stop offset="1" stop-color="#8a5a1c"/></linearGradient>'
        '<linearGradient id="wd" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#8a5530"/>'
        '<stop offset="0.5" stop-color="#b07440"/><stop offset="1" stop-color="#8a5530"/></linearGradient>'
        '<linearGradient id="wing" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#e5332c"/>'
        '<stop offset="0.4" stop-color="#f8cf3a"/><stop offset="0.6" stop-color="#3fae4a"/><stop offset="1" stop-color="#2f72d8"/></linearGradient>'
        '</defs>')


def svg(body, w=256, h=256):
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{DEFS}{body}</svg>'


def parrot(x, y, s=1.0, flip=False):
    sx = -s if flip else s
    return (f'<g transform="translate({x} {y}) scale({sx} {s})">'
            f'<path d="M-6 60 L-30 150 L-10 150 L4 70 Z" fill="#2f72d8" stroke="{INK}" stroke-width="7" stroke-linejoin="round"/>'
            f'<ellipse cx="0" cy="20" rx="40" ry="58" fill="#e5332c" stroke="{INK}" stroke-width="8"/>'
            f'<path d="M-30 0 C-70 20 -60 80 -20 90 C-10 60 -10 30 -30 0 Z" fill="url(#wing)" stroke="{INK}" stroke-width="7" stroke-linejoin="round"/>'
            f'<circle cx="8" cy="-46" r="34" fill="#e5332c" stroke="{INK}" stroke-width="8"/>'
            f'<ellipse cx="20" cy="-48" rx="14" ry="18" fill="#fbf7ee"/>'
            f'<circle cx="22" cy="-50" r="6" fill="{INK}"/>'
            f'<path d="M36 -44 C62 -46 62 -18 44 -12 C46 -24 42 -32 34 -32 Z" fill="#f4ecd6" stroke="{INK}" stroke-width="6" stroke-linejoin="round"/>'
            f'<path d="M-36 -70 C-20 -110 30 -110 48 -70 C20 -80 -10 -80 -36 -70 Z" fill="#16141c" stroke="{INK}" stroke-width="6"/>'
            f'<path d="M-30 -74 C-10 -82 20 -82 42 -74" fill="none" stroke="#e2b04f" stroke-width="6"/>'
            f'<path d="M-10 76 L-14 96 M10 76 L12 96" stroke="#5d5868" stroke-width="7" stroke-linecap="round"/>'
            f'</g>')


def run(name, text, size=256):
    p = os.path.join(here, name + ".svg")
    with open(p, "w") as f:
        f.write(text)
    subprocess.run(["magick", "-background", "none", p, "PNG32:" + os.path.join(here, name + ".png")], check=True)
    print(name)


def main():
    run("icon-hatch", svg('<rect x="40" y="40" width="176" height="176" rx="10" fill="url(#sky)" stroke="#4a2c18" stroke-width="18"/>'
                          '<ellipse cx="100" cy="110" rx="40" ry="14" fill="#fff" opacity="0.9"/><ellipse cx="160" cy="170" rx="44" ry="15" fill="#fff" opacity="0.9"/>'
                          '<path d="M30 30 L226 30 M30 226 L226 226" stroke="#d9b779" stroke-width="10"/>'))
    run("icon-gangplank", svg('<rect x="24" y="96" width="208" height="70" fill="url(#wd)" stroke="#1b1a22" stroke-width="8"/>'
                              '<path d="M24 120 L232 120 M24 143 L232 143" stroke="#5e3518" stroke-width="5"/>'
                              '<path d="M30 70 Q128 100 226 70" fill="none" stroke="#d9b779" stroke-width="10"/>'
                              '<path d="M30 60 L30 100 M226 60 L226 100" stroke="#4a2c18" stroke-width="12"/>'))
    run("icon-crane", svg('<rect x="70" y="40" width="26" height="190" fill="url(#wd)" stroke="#1b1a22" stroke-width="7"/>'
                          '<rect x="60" y="36" width="170" height="22" fill="url(#wd)" stroke="#1b1a22" stroke-width="7"/>'
                          '<path d="M210 58 L210 150" stroke="#d9b779" stroke-width="7"/>'
                          '<path d="M160 150 L260 150 M170 150 L210 110 L250 150" stroke="#d9b779" stroke-width="6" fill="none"/>'
                          '<rect x="160" y="150" width="100" height="20" fill="url(#wd)" stroke="#1b1a22" stroke-width="6"/>'
                          '<rect x="40" y="210" width="86" height="26" fill="#4a2c18" stroke="#1b1a22" stroke-width="7"/>'))
    run("icon-vane", svg('<path d="M128 70 L128 236" stroke="url(#br)" stroke-width="14"/><path d="M128 70 L128 236" stroke="#1b1a22" stroke-width="3"/>'
                         '<path d="M40 100 L190 100 L190 80 L230 110 L190 140 L190 120 L40 120 L60 110 Z" fill="url(#br)" stroke="#1b1a22" stroke-width="7" stroke-linejoin="round"/>'
                         '<path d="M30 50 C60 40 90 60 120 50 M140 40 C170 30 200 50 230 40" stroke="#4fa6e8" stroke-width="8" fill="none" stroke-linecap="round"/>'))
    run("icon-polly", svg(parrot(128, 128, 0.95)))
    run("icon-sail", svg('<path d="M120 20 L120 240" stroke="url(#wd)" stroke-width="14"/>'
                         '<path d="M40 40 C80 70 80 170 40 200 L200 200 C240 170 240 70 200 40 Z" fill="#f7efdc" stroke="#1b1a22" stroke-width="8" stroke-linejoin="round"/>'
                         '<path d="M56 110 L222 110 L218 140 L58 140 Z" fill="#d82a28"/>'))
    run("icon-cargo", svg('<rect x="40" y="110" width="100" height="100" fill="url(#wd)" stroke="#1b1a22" stroke-width="8"/>'
                          '<path d="M40 110 L140 210 M140 110 L40 210" stroke="#5e3518" stroke-width="7"/>'
                          '<ellipse cx="180" cy="120" rx="44" ry="18" fill="#7a4a26" stroke="#1b1a22" stroke-width="7"/>'
                          '<path d="M136 120 L140 200 C150 220 210 220 220 200 L224 120" fill="url(#wd)" stroke="#1b1a22" stroke-width="7"/>'
                          '<path d="M138 150 L222 150 M139 185 L221 185" stroke="#3a3540" stroke-width="7"/>'))
    run("icon-galley", svg('<circle cx="128" cy="128" r="118" fill="url(#sky)" stroke="#1b1a22" stroke-width="8"/>'
                           '<ellipse cx="128" cy="86" rx="70" ry="56" fill="#d82a28" stroke="#1b1a22" stroke-width="7"/>'
                           '<path d="M70 120 L100 170 M186 120 L156 170" stroke="#d9b779" stroke-width="6"/>'
                           '<path d="M78 168 L178 168 L166 200 L90 200 Z" fill="url(#wd)" stroke="#1b1a22" stroke-width="7"/>'
                           '<ellipse cx="60" cy="214" rx="50" ry="16" fill="#fff"/><ellipse cx="190" cy="220" rx="46" ry="14" fill="#fff"/>'))
    run("icon", svg('<circle cx="128" cy="128" r="120" fill="url(#sky)" stroke="#1b1a22" stroke-width="8"/>'
                    '<ellipse cx="60" cy="214" rx="56" ry="18" fill="#fff"/><ellipse cx="196" cy="222" rx="50" ry="16" fill="#fff"/>'
                    '<path d="M40 150 L216 150" stroke="url(#wd)" stroke-width="14"/>' + parrot(128, 108, 0.62)))
    run("banner", svg('<rect x="20" y="24" width="984" height="208" rx="26" fill="#22405f" fill-opacity="0.92" stroke="#4a2c18" stroke-width="14"/>'
                      '<rect x="44" y="46" width="936" height="164" rx="16" fill="none" stroke="#d9b779" stroke-width="10" stroke-dasharray="26 14"/>'
                      '<circle cx="62" cy="128" r="18" fill="url(#br)" stroke="#4a2c18" stroke-width="6"/>'
                      '<circle cx="962" cy="128" r="18" fill="url(#br)" stroke="#4a2c18" stroke-width="6"/>', 1024, 256))


if __name__ == "__main__":
    main()
