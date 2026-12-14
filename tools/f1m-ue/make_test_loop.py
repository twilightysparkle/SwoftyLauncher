"""Milestone 1 test scenery: a textured road along a stock race line on ground that follows it, as a glb.

    make_test_loop.py <race line json> <out.glb>

The race line json is the track lane's dump of a level's RaceSimTrackComponent (scratch/track/stock_bahrain.json:
m_trackNodes with m_pos in UE centimetres, m_trackEdges with inside/outside widths in metres, the pit node range and
the pit entrance and exit nodes). The road and the pit lane are written in glTF space with the pipeline's mapping
(glb.K), so after the import they lie on the race line the cars drive in the slot built from that track.
"""

import json
import math
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glb  # noqa: E402

STEP_M = 4.0
GRID_M = 40.0
MARGIN_M = 300.0


def catmull(points, closed, step):
    n = len(points)
    out = []
    segs = n if closed else n - 1
    for i in range(segs):
        p0 = points[(i - 1) % n] if closed or i > 0 else points[0]
        p1, p2 = points[i], points[(i + 1) % n]
        p3 = points[(i + 2) % n] if closed or i + 2 < n else points[-1]
        length = math.dist(p1, p2)
        k = max(1, int(length / step))
        for j in range(k):
            t = j / k
            t2, t3 = t * t, t * t * t
            out.append(tuple(0.5 * (2 * p1[c] + (-p0[c] + p2[c]) * t + (2 * p0[c] - 5 * p1[c] + 4 * p2[c] - p3[c]) * t2
                                    + (-p0[c] + 3 * p1[c] - 3 * p2[c] + p3[c]) * t3) for c in range(3)))
    if not closed:
        out.append(points[-1])
    return out


def widths(edges, count):
    per = {}
    for e in edges:
        node = e['m_trackNodeID']
        if node < count:
            ed = e.get('m_edgeData', {})
            per.setdefault(node, []).append(ed.get('m_insideEdge', 6.0) + ed.get('m_outsideEdge', 6.0))
    return [max(10.0, min(25.0, sum(per[i]) / len(per[i]))) if i in per else 14.0 for i in range(count)]


def ribbon(centre, half, closed, uv_repeat_m):
    """Vertices and triangles of a road along `centre` (metres, UE axes), `half` metres either side."""
    n = len(centre)
    pos, uvs, idx = [], [], []
    along = 0.0
    for i, p in enumerate(centre):
        a = centre[(i - 1) % n] if closed or i > 0 else centre[0]
        b = centre[(i + 1) % n] if closed or i < n - 1 else centre[-1]
        tx, ty = b[0] - a[0], b[1] - a[1]
        tl = math.hypot(tx, ty) or 1.0
        nx, ny = -ty / tl, tx / tl
        if i:
            along += math.dist(p, centre[i - 1])
        h = half[i] if isinstance(half, list) else half
        for side, u in ((-1, 0.0), (1, 1.0)):
            pos.append((p[0] + side * nx * h, p[1] + side * ny * h, p[2] + 0.03))
            uvs.append((u, along / uv_repeat_m))
    rows = n if closed else n - 1
    for i in range(rows):
        a, b = 2 * i, 2 * ((i + 1) % n)
        idx += [a, b, a + 1, a + 1, b, b + 1]
    return pos, uvs, idx


def ground(points, z_of):
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    x0, x1 = min(xs) - MARGIN_M, max(xs) + MARGIN_M
    y0, y1 = min(ys) - MARGIN_M, max(ys) + MARGIN_M
    nx, ny = int((x1 - x0) / GRID_M) + 1, int((y1 - y0) / GRID_M) + 1
    pos, uvs, idx = [], [], []
    for j in range(ny + 1):
        for i in range(nx + 1):
            x, y = x0 + i * GRID_M, y0 + j * GRID_M
            pos.append((x, y, z_of(x, y) - 0.4))
            uvs.append((x / 10.0, y / 10.0))
    for j in range(ny):
        for i in range(nx):
            a = j * (nx + 1) + i
            idx += [a, a + 1, a + nx + 1, a + 1, a + nx + 2, a + nx + 1]
    return pos, uvs, idx


def heights(points):
    def z_of(x, y):
        near = sorted(points, key=lambda p: (p[0] - x) ** 2 + (p[1] - y) ** 2)[:6]
        w = [1.0 / max(1.0, (p[0] - x) ** 2 + (p[1] - y) ** 2) for p in near]
        return sum(p[2] * k for p, k in zip(near, w)) / sum(w)
    return z_of


def noise_texture(size, base, spread, lines=False, seed=1):
    rng = random.Random(seed)
    px = bytearray()
    for y in range(size):
        for x in range(size):
            v = rng.randint(-spread, spread)
            if lines and (x < size * 0.025 or x > size * 0.975):
                px += bytes((235, 235, 230))
                continue
            px += bytes(max(0, min(255, c + v)) for c in base)
    return glb.png(size, size, px)


def to_gltf_metres(p_m_ue):
    return glb.from_ue((p_m_ue[0] * 100, p_m_ue[1] * 100, p_m_ue[2] * 100))


def normals(pos, idx):
    acc = [[0.0, 0.0, 0.0] for _ in pos]
    for t in range(0, len(idx), 3):
        a, b, c = (pos[idx[t + k]] for k in range(3))
        u = [b[i] - a[i] for i in range(3)]
        v = [c[i] - a[i] for i in range(3)]
        n = (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])
        for k in range(3):
            for i in range(3):
                acc[idx[t + k]][i] += n[i]
    out = []
    for n in acc:
        length = math.sqrt(sum(c * c for c in n)) or 1.0
        out.append(tuple(c / length for c in n))
    return out


def face_up(pos, idx):
    up = 0.0
    for t in range(0, len(idx), 3):
        a, b, c = (pos[idx[t + k]] for k in range(3))
        u = [b[i] - a[i] for i in range(3)]
        v = [c[i] - a[i] for i in range(3)]
        up += u[2] * v[0] - u[0] * v[2]
    if up >= 0:
        return idx
    return [i for t in range(0, len(idx), 3) for i in (idx[t], idx[t + 2], idx[t + 1])]


def main(src, out):
    d = json.load(open(src))
    count = d['m_trackNodesCount']
    nodes = [tuple(c / 100.0 for c in n['m_pos']) for n in d['m_trackNodes']]
    track = nodes[:count]
    w = widths(d['m_trackEdges'], count)
    line = catmull(track, True, STEP_M)
    seg_half = []
    for i in range(count):
        k = max(1, int(math.dist(track[i], track[(i + 1) % count]) / STEP_M))
        seg_half += [w[i] / 2] * k
    road = ribbon(line, seg_half, True, 20.0)
    pit_ids = [d['m_pitEntrance_RaceTrackNodeID']] + list(range(count, len(nodes))) + [d['m_pitExit_RaceTrackNodeID']]
    pit = ribbon(catmull([nodes[i] for i in pit_ids], False, STEP_M), 6.0, False, 20.0)
    floor = ground(nodes, heights(nodes))

    writer = glb.Writer('swofty f1m-ue make_test_loop')
    asphalt = writer.texture('T_TestAsphalt', noise_texture(256, (68, 68, 70), 10, lines=True, seed=2))
    pitlane = writer.texture('T_TestPitLane', noise_texture(256, (88, 86, 84), 8, lines=True, seed=3))
    grass = writer.texture('T_TestGrass', noise_texture(256, (70, 112, 48), 18, seed=4))
    materials = {
        'road': writer.material('M_TestAsphalt', asphalt, roughness=0.85),
        'pit': writer.material('M_TestPitLane', pitlane, roughness=0.85),
        'ground': writer.material('M_TestGrass', grass, roughness=0.95),
    }
    for name, (pos, uvs, idx), mat in (('TestRoad', road, 'road'), ('TestPitLane', pit, 'pit'),
                                       ('TestGround', floor, 'ground')):
        g = [to_gltf_metres(p) for p in pos]
        idx = face_up(g, idx)
        writer.node(name, writer.mesh(name, [{'positions': g, 'normals': normals(g, idx), 'uvs': uvs,
                                              'indices': idx, 'material': materials[mat]}]))
    writer.write(out)
    print(f'{out}: road {len(road[0])} vertices, pit lane {len(pit[0])}, ground {len(floor[0])}')


if __name__ == '__main__':
    if len(sys.argv) != 3:
        print(__doc__)
        sys.exit(2)
    main(sys.argv[1], sys.argv[2])
