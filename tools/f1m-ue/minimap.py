"""A port's track pictures: the base track's stock minimap SVGs with the port's lap drawn in place of the base's.

    minimap.py <stock minimap dir> <base UI name> <base race line json> <line.json> <out dir>
               [--picture <png> | --angle <degrees> [--mirror]]

The stock SVGs are `minimap<UI name><Variant>.svg` from the game's UIGameface pak (never committed). The base race
line json is the track lane's dump of the base level's RaceSimTrackComponent (m_trackNodes, m_trackNodesCount);
line.json is the port's line file (track generate::AiLine, lap points in the level's frame, centimetres).

The game draws a track picture as the lap seen from above, turned and mirrored as each circuit's artist chose. The
turn is found by fitting the base's own lap to its stock Medium picture over the eight quarter turns and mirrors.
--picture turns the port's lap instead as its creator's own top-down picture of it does (F1 25's track_installer
spline_large.png from port-export's textures, any 8-bit PNG with the lap drawn on a clear or dark ground): every
angle, mirrored and not, fitted to the picture's drawn pixels (needs numpy). --angle gives that turn by hand, in
degrees, after mirroring the lap's y with --mirror. The port's lap is drawn with the turn, fitted into each variant's
view with the base's margin. The variants with one outline (Small, SmallDark, SmallLight, Medium, Large, LargeDark)
get it in every `track` path, and the Small picture's finish line moves across the port's finish line (the start
line when the line file has no finish): stock Bahrain's marks its finish node 106, not its start node 107, 248 m
on. Background, the base's outline as a filled shape, gets the lap as a white stroke.

Minimap (the race view's live map, 340 square) keeps the base's turn whatever the flags: the game draws the car dots
over it through the level's MiniMapComponent, which maps the world onto the square turned by its yaw (stock
Bahrain's: yaw 90, so svg x = world y, svg y = -world x) and scaled to its RelativeScale3D, with its location at the
square's top left corner. Each port gets its own square in those axes, the lap centred across it and RACE_VIEW_MARGIN
from its top and its longer sides, as the stock pictures sit; the track builder gives the slot's level the same square
(tracks::minimap), and the frame is printed as the component's location, yaw and side. Its flag and DRS detection
blips move to the port's finish and detection points and its drs_zone paths follow the port's zones.
Sectors and Speed (1160 x 580) are fitted like the others: the lap in every track path, Bahrain's hatched infill and
corner labels out, the start and finish lines and the flag with its direction arrows on the port's, the sector paths
split at the line's sector points, the DRS detection dots, labels (with a leader) and dotted zone marks on the
port's zones, and Speed's segments classed by the lap's bend radius over 25 m each way at the race line's speed
14 * r^0.6 km/h: red under 140, yellow under 200, green under 300, the rest straight, runs under 30 m merged.
"""

import argparse
import functools
import json
import math
import os
import re
import struct
import zlib

RACE_VIEW_MARGIN = 0.08
VARIANTS = ['Small', 'SmallDark', 'SmallLight', 'Medium', 'Large', 'LargeDark', 'Background', 'Minimap', 'Sectors',
            'Speed']
SPEED_CLASSES = [(140.0, 'cls-7'), (200.0, 'cls-8'), (300.0, 'cls-9')]
BEND_CM = 2500.0
SHORTEST_CM = 3000.0
DRS_GREEN = '#12c000'
TOKEN = re.compile(r'[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?')
ARGS = {'M': 2, 'L': 2, 'H': 1, 'V': 1, 'C': 6, 'S': 4, 'Q': 4, 'T': 2, 'A': 7, 'Z': 0}


def path_points(d):
    out, cur, start, cmd, i = [], (0.0, 0.0), (0.0, 0.0), None, 0
    toks = TOKEN.findall(d)
    while i < len(toks):
        if toks[i].isalpha():
            cmd = toks[i]
            i += 1
            if cmd in 'Zz':
                cur = start
                out.append(cur)
                continue
        n = ARGS[cmd.upper()]
        a = [float(x) for x in toks[i:i + n]]
        i += n
        rel = cmd.islower()
        x0, y0 = cur if rel else (0.0, 0.0)
        u = cmd.upper()
        if u == 'H':
            cur = (a[0] + (cur[0] if rel else 0.0), cur[1])
        elif u == 'V':
            cur = (cur[0], a[0] + (cur[1] if rel else 0.0))
        else:
            cur = (a[-2] + x0, a[-1] + y0)
        if u == 'M':
            start = cur
            cmd = 'l' if rel else 'L'
        out.append(cur)
    return out


def turned(p, k):
    x, y = p
    if k & 4:
        x, y = y, x
    return (-x if k & 1 else x, -y if k & 2 else y)


def rotated(p, degrees, mirror):
    x, y = p
    if mirror:
        y = -y
    t = math.radians(degrees)
    return (x * math.cos(t) - y * math.sin(t), x * math.sin(t) + y * math.cos(t))


def png_pixels(np, path):
    data = open(path, 'rb').read()
    if data[:8] != b'\x89PNG\r\n\x1a\n':
        raise ValueError(f'{path} is not a PNG')
    i, idat, head = 8, b'', None
    while i < len(data):
        n, kind = struct.unpack('>I4s', data[i:i + 8])
        if kind == b'IHDR':
            head = struct.unpack('>IIBBBBB', data[i + 8:i + 21])
        elif kind == b'IDAT':
            idat += data[i + 8:i + 8 + n]
        i += 12 + n
    w, h, depth, color, _, _, interlace = head
    ch = {0: 1, 2: 3, 4: 2, 6: 4}.get(color)
    if depth != 8 or ch is None or interlace:
        raise ValueError(f'{path}: only 8-bit grey, RGB, grey+alpha or RGBA PNGs without interlacing are read')
    raw = np.frombuffer(zlib.decompress(idat), np.uint8).reshape(h, 1 + w * ch)
    img = np.zeros((h, w * ch), np.int32)
    prev = np.zeros(w * ch, np.int32)
    for y in range(h):
        kind, line = raw[y, 0], raw[y, 1:].astype(np.int32)
        if kind == 0:
            cur = line
        elif kind == 1:
            cur = np.cumsum(line.reshape(w, ch), axis=0).reshape(-1) & 255
        elif kind == 2:
            cur = (line + prev) & 255
        else:
            cur = line.copy()
            for x in range(w * ch):
                a = int(cur[x - ch]) if x >= ch else 0
                b = int(prev[x])
                if kind == 3:
                    cur[x] = (cur[x] + (a + b) // 2) & 255
                    continue
                c = int(prev[x - ch]) if x >= ch else 0
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                cur[x] = (cur[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        img[y] = cur
        prev = cur
    img = img.reshape(h, w, ch)
    ink = img[..., ch - 1] if ch in (2, 4) else img[..., :ch].max(axis=2)
    ys, xs = np.nonzero(ink > 128)
    return np.stack([xs, ys], 1).astype(np.float64)


def picture_turn(lap, path):
    import numpy as np

    def norm(p):
        p = p - p.mean(0)
        return p / np.sqrt((p ** 2).sum(1).mean())

    def chamfer(a, b):
        d = np.sqrt(((a[:, None, :] - b[None, :, :]) ** 2).sum(2))
        return float(d.min(1).mean() + d.min(0).mean()) / 2

    ink = png_pixels(np, path)
    if len(ink) < 50:
        raise ValueError(f'{path}: too few drawn pixels for a track picture')
    ink = norm(ink[np.random.default_rng(1).choice(len(ink), min(1500, len(ink)), replace=False)])
    pts = np.array(lap, np.float64)

    def score(degrees, mirror):
        return chamfer(norm(np.array([rotated(p, degrees, mirror) for p in pts])), ink)

    best = min((score(a, m), a, m) for m in (False, True) for a in range(0, 360, 2))
    _, a0, m0 = best
    best = min([best] + [(score(a0 + d / 4, m0), (a0 + d / 4) % 360, m0) for d in range(-8, 9) if d])
    return best


def fit(pts, size, margin):
    return fit_rect(pts, (size, size), margin)


def fit_rect(pts, box, margin):
    xs, ys = [q[0] for q in pts], [q[1] for q in pts]
    w, h = max(xs) - min(xs), max(ys) - min(ys)
    s = min((box[0] - 2 * margin) / w, (box[1] - 2 * margin) / h)
    ox = (box[0] - w * s) / 2 - min(xs) * s
    oy = (box[1] - h * s) / 2 - min(ys) * s
    return lambda q: (q[0] * s + ox, q[1] * s + oy)


def fit_bbox(pts, ref):
    xs, ys = [q[0] for q in pts], [q[1] for q in pts]
    rx, ry = [q[0] for q in ref], [q[1] for q in ref]
    w, h = max(xs) - min(xs), max(ys) - min(ys)
    s = min((max(rx) - min(rx)) / w, (max(ry) - min(ry)) / h)
    ox = (min(rx) + max(rx) - w * s) / 2 - min(xs) * s
    oy = (min(ry) + max(ry) - h * s) / 2 - min(ys) * s
    return lambda q: (q[0] * s + ox, q[1] * s + oy)


def race_view(pts, size, margin=RACE_VIEW_MARGIN):
    xs, ys = [q[0] for q in pts], [q[1] for q in pts]
    side = max(max(xs) - min(xs), max(ys) - min(ys)) / (1 - 2 * margin)
    x0 = (min(xs) + max(xs)) / 2 - side / 2
    y0 = min(ys) - margin * side
    s = size / side
    return (lambda q: ((q[0] - x0) * s, (q[1] - y0) * s)), (x0, y0), side


def world_frame(k, corner, side):
    ux, vx = turned((1.0, 0.0), k), turned((0.0, 1.0), k)
    det = ux[0] * vx[1] - vx[0] * ux[1]
    x = (corner[0] * vx[1] - vx[0] * corner[1]) / det
    y = (ux[0] * corner[1] - corner[0] * ux[1]) / det
    a = (vx[1] / det, -ux[1] / det)
    return (x, y), math.degrees(math.atan2(a[1], a[0])) % 360, side


def spread(pts, step):
    out = [pts[0]]
    for q in pts[1:]:
        if math.dist(q, out[-1]) >= step:
            out.append(q)
    return out


def distance_to(pts, ref):
    return sum(min(math.dist(p, r) for r in ref) for p in pts) / len(pts)


def view(svg):
    return box_of(svg)[0]


def box_of(svg):
    v = [float(x) for x in re.search(r'viewBox="([^"]+)"', svg).group(1).split()]
    return v[2], v[3]


def track_paths(svg):
    return re.findall(r'<path[^>]*\bid="track(?:-\d+)?"[^>]*>', svg)


def outline_paths(svg):
    group = re.search(r'<g id="track">(.*?)</g>', svg, re.S)
    if group and not track_paths(svg):
        return re.findall(r'<path[^>]*>', group.group(1))
    return track_paths(svg)


def margin_of(svg):
    w, h = box_of(svg)
    pts = [q for tag in outline_paths(svg) for q in path_points(re.search(r'\bd="([^"]+)"', tag).group(1))]
    xs, ys = [q[0] for q in pts], [q[1] for q in pts]
    return min(min(xs), w - max(xs), min(ys), h - max(ys)), pts


def nearest(pts, q):
    return min(range(len(pts)), key=lambda i: math.dist(pts[i], q))


def stretch(pts, a, b):
    n = len(pts)
    return [pts[(a + i) % n] for i in range((b - a) % n + 1)]


def poly(pts, closed=False):
    return 'M' + ' '.join(f'{x:.2f},{y:.2f}' for x, y in pts) + ('Z' if closed else '')


def heading(pts, i):
    (ax, ay), (bx, by) = pts[i], pts[(i + 1) % len(pts)]
    return math.atan2(by - ay, bx - ax)


def outward(pts, i):
    area = sum(pts[k - 1][0] * pts[k][1] - pts[k][0] * pts[k - 1][1] for k in range(len(pts)))
    t = heading(pts, i)
    side = 1.0 if area > 0 else -1.0
    return math.sin(t) * side, -math.cos(t) * side


def offset(pts, run, by):
    out = []
    for i in run:
        nx, ny = outward(pts, i)
        out.append((pts[i][0] + nx * by, pts[i][1] + ny * by))
    return out


def tag_of(svg, kind, ident):
    m = re.search(rf'<{kind}[^>]*\bid="{ident}"[^>]*/>', svg)
    return m.group(0) if m else None


def group_end(svg, i):
    depth = 0
    for t in re.finditer(r'<(/?)g\b[^>]*?(/?)>', svg[i:]):
        if t.group(2):
            continue
        depth += -1 if t.group(1) else 1
        if depth == 0:
            return i + t.end()
    return len(svg)


def group_of(svg, ident):
    m = re.search(rf'<g id="{ident}"', svg)
    return svg[m.start():group_end(svg, m.start())] if m else None


def across(tag, at, angle):
    x1, y1, x2, y2 = (float(re.search(rf'\b{a}="([^"]+)"', tag).group(1)) for a in ('x1', 'y1', 'x2', 'y2'))
    half = math.dist((x1, y1), (x2, y2)) / 2
    nx, ny = -math.sin(angle), math.cos(angle)
    out = tag
    for a, v in (('x1', at[0] - nx * half), ('y1', at[1] - ny * half), ('x2', at[0] + nx * half),
                 ('y2', at[1] + ny * half)):
        out = re.sub(rf'\b{a}="[^"]+"', f'{a}="{v:.2f}"', out)
    return out


def moved(group, frm, to, turn=0.0):
    return (f'<g transform="translate({to[0]:.2f} {to[1]:.2f}) rotate({math.degrees(turn):.2f}) '
            f'translate({-frm[0]:.2f} {-frm[1]:.2f})">{group}</g>')


def line_mid(tag):
    x1, y1, x2, y2 = (float(re.search(rf'\b{a}="([^"]+)"', tag).group(1)) for a in ('x1', 'y1', 'x2', 'y2'))
    return (x1 + x2) / 2, (y1 + y2) / 2


def circle_at(group):
    c = re.search(r'cx="([^"]+)" cy="([^"]+)"', group)
    return float(c.group(1)), float(c.group(2))


def rect_mid(group):
    r = re.search(r'<rect[^>]*\bx="([^"]+)" y="([^"]+)" width="([^"]+)" height="([^"]+)"', group)
    x, y, w, h = (float(v) for v in r.groups())
    return x + w / 2, y + h / 2, w, h


def speed_runs(lap):
    n = len(lap)
    at = [0.0]
    for i in range(1, n):
        at.append(at[-1] + math.dist(lap[i - 1], lap[i]))
    total = at[-1] + math.dist(lap[-1], lap[0])

    def point(d):
        d %= total
        i = max(j for j in range(n) if at[j] <= d)
        a, b = lap[i], lap[(i + 1) % n]
        u = (d - at[i]) / (math.dist(a, b) or 1.0)
        return a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u

    classes = []
    for i in range(n):
        a, b, c = point(at[i] - BEND_CM), lap[i], point(at[i] + BEND_CM)
        cross = abs((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
        r = math.inf if cross < 1e-6 else math.dist(a, b) * math.dist(b, c) * math.dist(c, a) / (2.0 * cross) / 100.0
        speed = 14.0 * r ** 0.6
        classes.append(next((k for top, k in SPEED_CLASSES if speed < top), None))
    runs = []
    for i, k in enumerate(classes):
        if runs and runs[-1][0] == k:
            runs[-1][2] = i
        else:
            runs.append([k, i, i])

    def length(r):
        return (at[(r[2] + 1) % n] - at[r[1]]) % total or (total if len(runs) == 1 else 0.0)

    def join():
        i = 0
        while len(runs) > 1 and i < len(runs):
            j = (i + 1) % len(runs)
            if runs[i][0] == runs[j][0]:
                runs[i][2] = runs[j][2]
                runs.pop(j)
                i = 0
            else:
                i += 1

    join()
    while len(runs) > 1:
        k = min(range(len(runs)), key=lambda i: length(runs[i]))
        if length(runs[k]) >= SHORTEST_CM:
            break
        p, q = (k - 1) % len(runs), (k + 1) % len(runs)
        if length(runs[p]) >= length(runs[q]):
            runs[p][2] = runs[k][2]
        else:
            runs[q][1] = runs[k][1]
        runs.pop(k)
        join()
    return runs


def strip_green(svg):
    style = re.search(r'<style>(.*?)</style>', svg, re.S)
    green = set()
    for selectors, body in re.findall(r'([^{}]+)\{([^}]*)\}', style.group(1) if style else ''):
        if DRS_GREEN in body:
            green |= {c.strip().lstrip('.') for c in selectors.split(',')}
    kept = []
    for m in re.finditer(r'<g id="(?:drs_detection_\d+|DRSZoneLabel[^"]*)"', svg):
        kept.append((m.start(), group_end(svg, m.start())))
    out, last = [], 0
    for m in re.finditer(r'<(?:rect|path|line|circle|polyline|polygon)\b[^>]*\bclass="([^"]+)"[^>]*/>', svg):
        if set(m.group(1).split()) & green and not any(a <= m.start() < b for a, b in kept):
            out.append(svg[last:m.start()])
            last = m.end()
    return ''.join(out) + svg[last:]


def drs_decor(svg, drawn, zones):
    last = None
    for i in range(8):
        g = group_of(svg, f'drs_detection_{i}')
        if g:
            last = svg.index(g) + len(g)
    if last is None:
        return svg
    out = []
    for det, a, b in zones:
        run = list(range(a, a + (b - a) % len(drawn) + 1))
        run = [i % len(drawn) for i in run]
        side = offset(drawn, run, 22.0)
        out.append(f'<path fill="none" stroke="{DRS_GREEN}" stroke-width="4" stroke-dasharray="2 4" d="{poly(side)}"/>')
        for i, end in ((run[0], side[0]), (run[-1], side[-1])):
            nx, ny = outward(drawn, i)
            out.append(f'<line fill="none" stroke="{DRS_GREEN}" stroke-width="4" x1="{end[0] - nx * 4:.2f}" '
                       f'y1="{end[1] - ny * 4:.2f}" x2="{end[0] + nx * 4:.2f}" y2="{end[1] + ny * 4:.2f}"/>')
    return svg[:last] + ''.join(out) + svg[last:]


def extras(svg, variant, drawn, f, base_drawn, base_finish, line, turn):
    def t(q):
        return f(turn((q[0], q[1])))

    start = t(line['start'])
    finish = t(line.get('finish') or line['start'])
    at_finish = nearest(drawn, finish)
    rotate = heading(drawn, at_finish) - heading(base_drawn, base_finish) if base_drawn else 0.0
    stock_line = tag_of(svg, 'line', 'finish')
    pivot = line_mid(stock_line) if stock_line else base_drawn[base_finish] if base_drawn else None
    track_tag = tag_of(svg, 'path', 'track')
    if track_tag and variant in ('Sectors', 'Speed'):
        after = svg.index(track_tag) + len(track_tag)
        if svg.startswith('<g class="cls-2">', after):
            svg = svg[:after] + svg[group_end(svg, after):]
    flag_direction = group_of(svg, 'FlagDirection')
    flag = flag_direction or group_of(svg, 'Flag')
    if flag and pivot:
        svg = svg.replace(flag, moved(flag, pivot, finish, rotate))
    elif stock_line and base_drawn:
        reach = 0.15 * max(box_of(svg))
        for tag in re.findall(r'<polygon[^>]*\bpoints="[^"]+"[^>]*/>', svg):
            xy = [float(v) for v in re.split(r'[\s,]+', re.search(r'points="([^"]+)"', tag).group(1).strip())]
            mid = (sum(xy[0::2]) / len(xy[0::2]), sum(xy[1::2]) / len(xy[1::2]))
            if math.dist(mid, pivot) < reach:
                svg = svg.replace(tag, moved(tag, pivot, finish, rotate))
    for ident, at in (('start', start), ('finish', finish)):
        tag = tag_of(svg, 'line', ident)
        if tag:
            svg = svg.replace(tag, across(tag, at, heading(drawn, nearest(drawn, at))))
    drs = line.get('drs') or []
    zones = [(nearest(drawn, t(z[0])), nearest(drawn, t(z[1])), nearest(drawn, t(z[2]))) for z in drs]
    if variant == 'Minimap':
        for i in range(8):
            g = group_of(svg, 'DRS_Zone' if i == 0 else f'DRS_Zone-{i + 1}')
            if g:
                svg = svg.replace(g, moved(g, circle_at(g), drawn[zones[i][0]]) if i < len(zones) else '')
            zone = tag_of(svg, 'path', f'drs_zone_{i}')
            if zone:
                d = poly(stretch(drawn, zones[i][1], zones[i][2])) if i < len(zones) else None
                svg = svg.replace(zone, re.sub(r'\bd="[^"]+"', f'd="{d}"', zone) if d else '')
    if variant in ('Sectors', 'Speed'):
        if variant == 'Sectors':
            svg = drs_decor(strip_green(svg), drawn, zones)
        leaders = []
        for i in range(8):
            g = group_of(svg, f'drs_detection_{i}')
            label = group_of(svg, 'DRSZoneLabel' if i == 0 else f'DRSZoneLabel-{i + 1}')
            if g:
                dot = drawn[zones[i][0]] if i < len(zones) else None
                svg = svg.replace(g, moved(g, circle_at(g), dot) if dot else '')
            if label:
                if i >= len(zones):
                    svg = svg.replace(label, '')
                    continue
                dot = drawn[zones[i][0]]
                nx, ny = outward(drawn, zones[i][0])
                cx, cy, w, h = rect_mid(label)
                reach = 22.0 + math.hypot(w * nx, h * ny) / 2 + 12.0
                to = (dot[0] + nx * reach, dot[1] + ny * reach)
                leaders.append(f'<line fill="none" stroke="{DRS_GREEN}" stroke-width="2" x1="{dot[0]:.2f}" '
                               f'y1="{dot[1]:.2f}" x2="{to[0]:.2f}" y2="{to[1]:.2f}"/>')
                svg = svg.replace(label, moved(label, (cx, cy), to))
        anchor = re.search(r'<g transform="[^"]*"><g id="DRSZoneLabel"', svg)
        if anchor and leaders:
            svg = svg[:anchor.start()] + ''.join(leaders) + svg[anchor.start():]
        corners = group_of(svg, 'CornerLabels')
        if corners:
            svg = svg.replace(corners, '')
    if variant == 'Sectors':
        cuts = [at_finish] + [nearest(drawn, t(q)) for q in line.get('sectors') or []]
        for i in range(3):
            tag = tag_of(svg, 'path', f'sector_{i}')
            if tag and len(cuts) == 3:
                d = poly(stretch(drawn, cuts[i], cuts[(i + 1) % 3]))
                svg = svg.replace(tag, re.sub(r'\bd="[^"]+"', f'd="{d}"', tag))
    if variant == 'Speed':
        svg = re.sub(r'<path id="(?:straight|short|medium|long)_\d+(?:-2)?"[^>]*/>', '', svg)
        out = []
        n = len(drawn)
        for k, a, b in speed_runs([turn((q[0], q[1])) for q in line['lap']]):
            d = poly([drawn[(a + i) % n] for i in range((b - a) % n + 2)])
            out += [f'<path class="{c}" d="{d}"/>' for c in (['cls-5', 'cls-6'] if k is None else [k])]
        anchor = tag_of(svg, 'path', 'track-2') or tag_of(svg, 'path', 'track')
        if anchor:
            svg = svg.replace(anchor, anchor + ''.join(out))
        elif out:
            end = svg.rfind('</svg>')
            svg = svg[:end] + ''.join(out) + svg[end:] if end >= 0 else svg + ''.join(out)
    return svg


def base_turn(stock, ui, base_json):
    base = json.load(open(base_json))
    base_lap = [(n['m_pos'][0], n['m_pos'][1]) for n in base['m_trackNodes'][:base['m_trackNodesCount']]]
    medium = open(os.path.join(stock, f'minimap{ui}Medium.svg')).read()
    margin, ref = margin_of(medium)
    ref = spread(ref, 1.0)
    scores = []
    for k in range(8):
        q = [turned(p, k) for p in base_lap]
        f = fit(q, view(medium), margin)
        scores.append((distance_to([f(p) for p in q], ref), k))
    err, k = min(scores)
    print(f'{ui}: turn {k} (swap {bool(k & 4)}, mirror x {bool(k & 1)}, y {bool(k & 2)}), mean error {err:.2f} '
          f'of {view(medium):.0f}', flush=True)
    return k


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ('stock', 'ui', 'base_json', 'line_json', 'out'):
        ap.add_argument(name)
    how = ap.add_mutually_exclusive_group()
    how.add_argument('--picture')
    how.add_argument('--angle', type=float)
    ap.add_argument('--mirror', action='store_true')
    args = ap.parse_args()
    if args.mirror and args.angle is None:
        ap.error('--mirror goes with --angle')
    stock, ui, out = args.stock, args.ui, args.out
    line = json.load(open(args.line_json))
    lap = [(q[0], q[1]) for q in line['lap']]
    has_base = os.path.exists(args.base_json) and os.path.exists(os.path.join(stock, f'minimap{ui}Medium.svg'))
    k = base_turn(stock, ui, args.base_json) if has_base else None
    if args.picture:
        err, degrees, mirror = picture_turn(lap, args.picture)
        print(f'{args.picture}: angle {degrees:g}{" mirrored" if mirror else ""}, mean error {err:.3f} of the '
              'picture\'s spread', flush=True)
        turn = functools.partial(rotated, degrees=degrees, mirror=mirror)
    elif args.angle is not None:
        turn = functools.partial(rotated, degrees=args.angle, mirror=args.mirror)
    elif has_base:
        turn = functools.partial(turned, k=k)
    else:
        ap.error('without the base race line and its Medium picture, give the turn with --picture or --angle')
    os.makedirs(out, exist_ok=True)
    port = [turn(p) for p in lap]
    base_lap, base_finish = None, 0
    if has_base:
        base = json.load(open(args.base_json))
        base_lap = [turned((n['m_pos'][0], n['m_pos'][1]), k)
                    for n in base['m_trackNodes'][:base['m_trackNodesCount']]]
        base_finish = min(base.get('m_finishLineNodeID', 0), len(base_lap) - 1)
    for variant in VARIANTS:
        src = os.path.join(stock, f'minimap{ui}{variant}.svg')
        if not os.path.exists(src):
            continue
        svg = open(src).read()
        box = box_of(svg)
        vm, stock_pts = margin_of(svg)
        framed = variant == 'Minimap' and base_lap is not None
        vturn = functools.partial(turned, k=k) if framed else turn
        vport = [vturn(p) for p in lap] if framed else port
        if framed:
            f, corner, side = race_view(vport, box[0])
            (x, y), yaw, side = world_frame(k, corner, side)
            print(f'{variant}: the slot level\'s MiniMapComponent: location ({x:.0f}, {y:.0f}), yaw {yaw:g}, '
                  f'side {side:.0f} cm', flush=True)
        else:
            f = fit_rect(port, box, vm)
        drawn = [f(p) for p in vport]
        d = poly(drawn, closed=True)
        if track_paths(svg):
            for tag in track_paths(svg):
                svg = svg.replace(tag, re.sub(r'\bd="[^"]+"', f'd="{d}"', tag))
        else:
            width = box[0] * 0.024
            svg = re.sub(r'<g id="track">.*?</g>', f'<g id="track"><path fill="none" stroke="#fff" '
                         f'stroke-width="{width:.1f}" stroke-linejoin="round" d="{d}"/></g>', svg, flags=re.S)
        base_drawn = [fit_bbox(base_lap, stock_pts)(p) for p in base_lap] if base_lap else None
        svg = extras(svg, variant, drawn, f, base_drawn, base_finish, line, vturn)
        dst = os.path.join(out, f'{variant.lower()}.svg')
        open(dst, 'w').write(svg)
        print(f'{dst}: {len(port)} points in {box[0]:.0f}x{box[1]:.0f}, margin {vm:.1f}', flush=True)


if __name__ == '__main__':
    main()
