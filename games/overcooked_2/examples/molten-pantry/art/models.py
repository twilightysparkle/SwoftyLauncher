"""Molten Pantry models and textures. Run: python3 models.py (writes the .obj files and renders the .svg art to .png with magick)."""

import math
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "maps-shared"))

from objkit import Atlas, Mesh, box, cylinder, disc, lathe, sphere  # noqa: E402

A = Atlas(512, 512)
PEPPER = A.region(0, 0, 256, 128)
STALK = A.region(256, 0, 384, 128)
FLESH = A.region(384, 0, 512, 128)
SKIN = A.region(0, 128, 256, 256)
GOLD = A.region(256, 128, 384, 256)
CHAR = A.region(384, 128, 512, 256)
BASALT = A.region(0, 256, 128, 384)
COALS = A.region(128, 256, 256, 384)
IRON = A.region(256, 256, 384, 384)
BRASS = A.region(384, 256, 512, 384)
EMBER = A.region(0, 384, 128, 512)
SEAR = A.region(128, 384, 256, 512)
BUTTER = A.region(256, 384, 384, 512)
GRATE = A.region(384, 384, 512, 512)


SIZE = {"magma-pepper": 1.25, "magma-pepper-chopped": 1.1, "magma-pepper-forged": 1.1, "ember-potato": 1.3,
        "ember-potato-forged": 1.2}


def out(mesh, name):
    k = SIZE.get(name, 1.0)
    if k != 1.0:
        mesh = mesh.scale(k)
    mesh.write(os.path.join(here, name + ".obj"), name)


def pepper_body(scale=1.0):
    prof = [(0.0, 0.0), (0.03, 0.005), (0.08, 0.03), (0.12, 0.08), (0.135, 0.14), (0.13, 0.2), (0.115, 0.25),
            (0.085, 0.285), (0.04, 0.3), (0.0, 0.302)]
    m = lathe([(r * scale, y * scale) for r, y in prof], PEPPER, seg=28,
              radius=lambda th, j: 1.0 + 0.13 * math.cos(4 * th) * min(1.0, j / 3.0))
    return m


def magma_pepper():
    m = pepper_body()
    m.add(cylinder(0.022, 0.07, STALK, seg=8, cap_region=STALK).rot_z(14).move(0.0, 0.29, 0.0))
    m.add(lathe([(0.0, 0.0), (0.06, 0.0), (0.05, 0.02), (0.0, 0.025)], STALK, seg=10).move(0, 0.285, 0))
    m.add(sphere(0.018, STALK, seg=8, rings=5).move(0.018, 0.355, 0.0))
    return m


def ring(r, h, region, cap):
    m = cylinder(r, h, region, seg=16, cap_region=cap)
    return m


def magma_pepper_chopped():
    m = Mesh()
    for (x, z, rot, r) in [(-0.08, 0.03, 15, 0.075), (0.02, -0.06, 60, 0.07), (0.09, 0.04, -25, 0.068),
                           (-0.01, 0.08, 110, 0.065), (0.0, 0.0, 35, 0.06)]:
        s = ring(r, 0.062, PEPPER, FLESH).scale(1.0, 1.0, 0.82).rot_y(rot)
        y = 0.0 if (x, z) != (0.0, 0.0) else 0.05
        m.add(s.move(x, y, z))
    m.add(cylinder(0.018, 0.06, STALK, seg=8, cap_region=STALK).rot_z(80).move(0.12, 0.03, -0.08))
    return m


def magma_pepper_forged():
    m = Mesh()
    for k, (x, z, rot, tilt) in enumerate([(-0.06, -0.04, 20, 0), (0.05, -0.02, -15, 0), (-0.02, 0.06, 75, 0),
                                           (0.0, 0.0, 40, 8), (0.07, 0.07, 100, 6)]):
        y = 0.0 if k < 3 else 0.055
        strip = box(0.24, 0.065, 0.075, SEAR, sides={"+y": SEAR, "-y": CHAR}).rot_z(tilt).rot_y(rot).move(x, y, z)
        m.add(strip)
    for (x, z) in [(0.1, -0.08), (-0.11, 0.05), (0.02, 0.12)]:
        m.add(sphere(0.02, EMBER, seg=8, rings=5).move(x, 0.0, z))
    return m


def potato_body(region):
    return sphere(0.13, region, seg=26, rings=14).scale(1.25, 0.78, 0.95).map(
        lambda p: (p[0] * (1.0 + 0.06 * math.sin(p[2] * 31.0)), p[1] * (1.0 + 0.05 * math.cos(p[0] * 27.0)), p[2]))


def ember_potato():
    m = potato_body(SKIN)
    for (x, y, z, s) in [(0.07, 0.17, 0.05, 0.016), (-0.09, 0.15, -0.03, 0.014), (0.0, 0.2, -0.05, 0.012),
                         (-0.04, 0.12, 0.1, 0.013)]:
        m.add(sphere(s, EMBER, seg=6, rings=4).scale(1.0, 0.5, 1.0).move(x, y, z))
    return m


def ember_potato_forged():
    m = Mesh()
    base = potato_body(CHAR).map(lambda p: (p[0], min(p[1], 0.16), p[2]))
    m.add(base)
    m.add(disc(0.11, 0.161, GOLD, seg=24).scale(1.3, 1.0, 0.85))
    for side in (-1, 1):
        flap = lathe([(0.0, 0.0), (0.12, 0.0), (0.12, 0.03), (0.0, 0.035)], CHAR, seg=16).scale(1.2, 1.0, 0.45)
        m.add(flap.rot_z(side * 28).move(side * 0.1, 0.15, 0.0))
    m.add(box(0.09, 0.04, 0.09, BUTTER).rot_y(30).move(0.0, 0.16, 0.0))
    m.add(sphere(0.03, BUTTER, seg=10, rings=6).scale(1.2, 0.5, 1.2).move(0.0, 0.18, 0.0))
    for (x, z) in [(0.05, 0.03), (-0.05, -0.02), (0.02, -0.05)]:
        m.add(sphere(0.012, EMBER, seg=6, rings=4).move(x, 0.165, z))
    return m


def forge():
    m = Mesh()
    sides = 8
    base = lathe([(0.0, 0.0), (0.34, 0.0), (0.35, 0.04), (0.33, 0.16), (0.3, 0.2), (0.26, 0.2), (0.25, 0.12)],
                 BASALT, seg=sides, radius=lambda th, j: 1.0 / math.cos(math.pi / sides))
    m.add(base.rot_y(22.5))
    m.add(disc(0.255, 0.12, COALS, seg=20))
    for k in range(9):
        a = 2 * math.pi * k / 9 + 0.3
        r = 0.15 if k % 2 else 0.09
        m.add(sphere(0.045, COALS, seg=8, rings=5).scale(1.0, 0.55, 1.0).move(r * math.cos(a), 0.12, r * math.sin(a)))
    for i in range(-3, 4):
        bar = box(0.035, 0.022, 0.5, GRATE).move(i * 0.07, 0.2, 0.0)
        m.add(bar)
    m.add(box(0.5, 0.022, 0.035, GRATE).move(0, 0.2, 0.2))
    m.add(box(0.5, 0.022, 0.035, GRATE).move(0, 0.2, -0.2))
    for side in (-1, 1):
        m.add(box(0.06, 0.06, 0.12, BRASS).move(side * 0.34, 0.08, 0.0))
    return m


SVG = {}

SVG["atlas"] = """<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <defs>
    <linearGradient id="pep" x1="0" y1="1" x2="0" y2="0">
      <stop offset="0" stop-color="#ffcf3a"/><stop offset="0.35" stop-color="#ff7a1a"/><stop offset="0.8" stop-color="#d2210f"/><stop offset="1" stop-color="#8a0f0a"/>
    </linearGradient>
    <linearGradient id="skin" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#5a3a2a"/><stop offset="1" stop-color="#3a241a"/>
    </linearGradient>
    <radialGradient id="gold" cx="0.5" cy="0.5" r="0.6">
      <stop offset="0" stop-color="#fff2a8"/><stop offset="0.6" stop-color="#ffd25a"/><stop offset="1" stop-color="#e09a2c"/>
    </radialGradient>
    <radialGradient id="coal" cx="0.5" cy="0.5" r="0.7">
      <stop offset="0" stop-color="#fff1a0"/><stop offset="0.35" stop-color="#ff9a1e"/><stop offset="0.75" stop-color="#d83a0a"/><stop offset="1" stop-color="#5a1206"/>
    </radialGradient>
    <linearGradient id="iron" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#55505a"/><stop offset="1" stop-color="#1e1b22"/>
    </linearGradient>
    <linearGradient id="brass" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#ffe08a"/><stop offset="0.5" stop-color="#d49a32"/><stop offset="1" stop-color="#7a4f14"/>
    </linearGradient>
    <radialGradient id="ember" cx="0.5" cy="0.5" r="0.55">
      <stop offset="0" stop-color="#ffffd0"/><stop offset="0.5" stop-color="#ffc23a"/><stop offset="1" stop-color="#ff5a0a"/>
    </radialGradient>
    <linearGradient id="butter" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#fff0a0"/><stop offset="1" stop-color="#ff9a2a"/>
    </linearGradient>
    <filter id="grain"><feTurbulence type="fractalNoise" baseFrequency="0.09" numOctaves="3" seed="7"/>
      <feColorMatrix type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 -0.9 0.55"/><feComposite in2="SourceGraphic" operator="in"/></filter>
  </defs>
  <rect x="0" y="0" width="256" height="128" fill="url(#pep)"/>
  <g stroke="#ffe36a" stroke-width="3" fill="none" opacity="0.85">
    <path d="M30 128 L38 96 L30 70 L44 40"/><path d="M96 128 L90 100 L104 76 L98 50"/><path d="M160 128 L170 98 L158 80"/><path d="M220 128 L214 104 L226 84 L218 60"/>
  </g>
  <rect x="0" y="0" width="256" height="128" fill="#000" filter="url(#grain)" opacity="0.35"/>
  <rect x="256" y="0" width="128" height="128" fill="#2c3a1e"/>
  <g stroke="#4f6a2a" stroke-width="4"><path d="M270 0 L276 128 M310 0 L306 128 M350 0 L354 128"/></g>
  <rect x="384" y="0" width="128" height="128" fill="#ff8a24"/>
  <circle cx="448" cy="64" r="46" fill="#ffd24a"/>
  <g fill="#fff6c8"><circle cx="440" cy="52" r="6"/><circle cx="462" cy="70" r="5"/><circle cx="446" cy="82" r="5"/><circle cx="430" cy="68" r="4"/></g>
  <circle cx="448" cy="64" r="58" fill="none" stroke="#c0200c" stroke-width="12"/>
  <rect x="0" y="128" width="256" height="128" fill="url(#skin)"/>
  <g stroke="#ff7a1a" stroke-width="3" fill="none" opacity="0.9">
    <path d="M20 150 L44 166 L40 190"/><path d="M110 140 L120 170 L146 178"/><path d="M190 200 L210 220 L236 214"/><path d="M60 230 L80 214"/>
  </g>
  <g fill="#2a180f"><circle cx="70" cy="160" r="5"/><circle cx="170" cy="150" r="4"/><circle cx="140" cy="226" r="5"/><circle cx="226" cy="170" r="4"/></g>
  <rect x="0" y="128" width="256" height="128" fill="#000" filter="url(#grain)" opacity="0.3"/>
  <rect x="256" y="128" width="128" height="128" fill="url(#gold)"/>
  <g fill="#fff8cc" opacity="0.8"><circle cx="290" cy="160" r="5"/><circle cx="340" cy="200" r="6"/><circle cx="306" cy="230" r="4"/></g>
  <rect x="384" y="128" width="128" height="128" fill="#2a1a14"/>
  <g stroke="#ff6a12" stroke-width="3" fill="none"><path d="M392 150 L420 168 L414 196 L440 212"/><path d="M470 140 L480 170 L506 182"/><path d="M450 240 L470 222"/></g>
  <rect x="384" y="128" width="128" height="128" fill="#000" filter="url(#grain)" opacity="0.4"/>
  <rect x="0" y="256" width="128" height="128" fill="#2a2730"/>
  <g stroke="#15131a" stroke-width="5" fill="none"><path d="M0 300 L128 296 M0 344 L128 348 M40 256 L44 300 M90 300 L86 344 M30 344 L34 384"/></g>
  <g stroke="#ff6a14" stroke-width="2" fill="none" opacity="0.7"><path d="M60 270 L70 290 L64 296"/><path d="M100 356 L112 370"/></g>
  <rect x="0" y="256" width="128" height="128" fill="#000" filter="url(#grain)" opacity="0.5"/>
  <rect x="128" y="256" width="128" height="128" fill="url(#coal)"/>
  <g fill="#3a0e06" opacity="0.55"><circle cx="150" cy="280" r="10"/><circle cx="230" cy="300" r="12"/><circle cx="170" cy="360" r="11"/><circle cx="236" cy="366" r="8"/></g>
  <rect x="256" y="256" width="128" height="128" fill="url(#iron)"/>
  <path d="M256 268 L384 268" stroke="#8a8494" stroke-width="5" opacity="0.6"/>
  <rect x="384" y="256" width="128" height="128" fill="url(#brass)"/>
  <path d="M384 276 L512 276" stroke="#fff3c0" stroke-width="5" opacity="0.6"/>
  <rect x="0" y="384" width="128" height="128" fill="url(#ember)"/>
  <rect x="128" y="384" width="128" height="128" fill="#b8240e"/>
  <g stroke="#2a0c06" stroke-width="9"><path d="M140 384 L140 512 M172 384 L172 512 M204 384 L204 512 M236 384 L236 512"/></g>
  <g fill="#ffb030" opacity="0.8"><circle cx="156" cy="420" r="5"/><circle cx="220" cy="470" r="5"/></g>
  <rect x="256" y="384" width="128" height="128" fill="url(#butter)"/>
  <rect x="384" y="384" width="128" height="128" fill="#26222a"/>
  <path d="M384 396 L512 396" stroke="#77707e" stroke-width="6"/>
</svg>
"""


def icon(body, bg="#3a1a12", glow="#ff7a1a"):
    return """<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
  <defs>
    <radialGradient id="g" cx="0.5" cy="0.55" r="0.5"><stop offset="0" stop-color="%s" stop-opacity="0.75"/><stop offset="1" stop-color="%s" stop-opacity="0"/></radialGradient>
  </defs>
  <circle cx="128" cy="134" r="120" fill="url(#g)"/>
  %s
</svg>
""" % (glow, glow, body)


OUT = "#1c0d08"
PEPPER_SVG = """<g stroke="%s" stroke-width="10" stroke-linejoin="round" stroke-linecap="round">
    <path d="M120 64 C70 60 46 104 58 150 C70 196 112 230 150 236 C140 200 168 170 176 132 C186 88 160 66 120 64 Z" fill="#e8360f"/>
    <path d="M118 66 C116 46 128 30 148 22" fill="none" stroke-width="12"/>
    <path d="M118 66 C116 46 128 30 148 22" fill="none" stroke="#4f7a2a" stroke-width="6"/>
    <path d="M96 66 C104 52 136 52 146 70 C128 78 110 78 96 66 Z" fill="#4f7a2a"/>
  </g>
  <g stroke="#ffd34a" stroke-width="6" fill="none" stroke-linecap="round"><path d="M86 110 L100 132 L92 156"/><path d="M140 104 L134 130 L150 150"/><path d="M116 176 L126 200"/></g>
  <path d="M76 100 C72 120 76 140 86 158" stroke="#ff9a6a" stroke-width="8" fill="none" stroke-linecap="round" opacity="0.8"/>""" % OUT
POTATO_SVG = """<g stroke="%s" stroke-width="10" stroke-linejoin="round">
    <path d="M44 140 C40 96 84 70 132 72 C186 74 220 104 214 146 C208 188 166 206 120 202 C76 198 46 178 44 140 Z" fill="#5c3a28"/>
  </g>
  <g stroke="#ff8a1e" stroke-width="7" fill="none" stroke-linecap="round"><path d="M80 110 L104 128 L96 156"/><path d="M150 98 L156 128 L184 140"/><path d="M128 170 L150 186"/></g>
  <g fill="#2a170e"><circle cx="70" cy="150" r="7"/><circle cx="180" cy="110" r="6"/><circle cx="124" cy="104" r="6"/></g>""" % OUT
FORGED_POTATO_SVG = """<g stroke="%s" stroke-width="10" stroke-linejoin="round">
    <ellipse cx="128" cy="196" rx="104" ry="30" fill="#efe1c2"/>
    <path d="M40 150 C36 112 80 92 128 92 C176 92 220 112 216 150 C212 186 172 204 128 204 C84 204 44 186 40 150 Z" fill="#2a1a14"/>
    <path d="M62 136 C80 112 176 112 194 136 C176 158 80 158 62 136 Z" fill="#ffd25a"/>
    <rect x="106" y="112" width="44" height="30" rx="6" fill="#ffb02a"/>
  </g>
  <g fill="#fff3b0"><circle cx="90" cy="138" r="5"/><circle cx="168" cy="140" r="5"/></g>
  <g stroke="#ff6a12" stroke-width="6" fill="none" stroke-linecap="round"><path d="M70 172 L88 180"/><path d="M168 176 L188 168"/></g>""" % OUT
PLATTER_SVG = """<g stroke="%s" stroke-width="10" stroke-linejoin="round">
    <ellipse cx="128" cy="190" rx="112" ry="34" fill="#efe1c2"/>
    <path d="M30 150 C28 120 64 104 104 104 C142 104 172 120 170 150 C168 176 140 190 104 190 C66 190 32 178 30 150 Z" fill="#2a1a14"/>
    <path d="M48 140 C62 122 146 122 156 140 C140 158 64 158 48 140 Z" fill="#ffd25a"/>
  </g>
  <g stroke="%s" stroke-width="8" stroke-linejoin="round">
    <rect x="140" y="112" width="96" height="26" rx="6" fill="#c42a10" transform="rotate(-20 188 125)"/>
    <rect x="132" y="140" width="96" height="26" rx="6" fill="#d8361a" transform="rotate(12 180 153)"/>
  </g>
  <g stroke="#2a0c06" stroke-width="5"><path d="M162 104 L168 132 M190 96 L196 124 M156 146 L152 172 M184 150 L180 176"/></g>""" % (OUT, OUT)
FORGE_SVG = """<g stroke="%s" stroke-width="10" stroke-linejoin="round">
    <path d="M40 120 L216 120 L204 214 L52 214 Z" fill="#2c2832"/>
    <ellipse cx="128" cy="122" rx="88" ry="22" fill="#ff8a1e"/>
    <path d="M44 106 L212 106" stroke-width="12"/>
    <path d="M60 100 L196 100 M60 112 L196 112" stroke="#3a3540" stroke-width="7"/>
    <rect x="200" y="150" width="34" height="40" rx="6" fill="#d49a32"/>
  </g>
  <g fill="#ffe27a"><circle cx="100" cy="124" r="7"/><circle cx="150" cy="128" r="6"/><circle cx="128" cy="118" r="5"/></g>
  <g fill="#ffb030"><circle cx="96" cy="74" r="6"/><circle cx="140" cy="56" r="5"/><circle cx="168" cy="80" r="4"/></g>""" % OUT
ADDON_SVG = """<rect x="8" y="8" width="240" height="240" rx="40" fill="#1a1214"/>
  <circle cx="128" cy="150" r="110" fill="url(#g)"/>
  <g transform="translate(18 34) scale(0.62)">%s</g>
  <g transform="translate(100 96) scale(0.56)">%s</g>""" % (FORGE_SVG, PEPPER_SVG)

SVG["icon"] = icon(ADDON_SVG)
SVG["magma-pepper"] = icon(PEPPER_SVG)
SVG["ember-potato"] = icon(POTATO_SVG)
SVG["lava-jacket"] = icon(FORGED_POTATO_SVG, glow="#ffb02a")
SVG["molten-platter"] = icon(PLATTER_SVG, glow="#ff5a1a")
SVG["forge"] = icon(FORGE_SVG)


def render():
    for name, text in SVG.items():
        svg = os.path.join(here, name + ".svg")
        with open(svg, "w") as f:
            f.write(text)
        png = os.path.join(here, name + ".png")
        subprocess.run(["magick", "-background", "none", svg, png], check=True)
        print("rendered", png)


if __name__ == "__main__":
    out(magma_pepper(), "magma-pepper")
    out(magma_pepper_chopped(), "magma-pepper-chopped")
    out(magma_pepper_forged(), "magma-pepper-forged")
    out(ember_potato(), "ember-potato")
    out(ember_potato_forged(), "ember-potato-forged")
    out(forge(), "forge")
    render()
