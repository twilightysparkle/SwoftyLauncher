"""A port's run-off: how far past the track limit the first wall or barrier stands, either side of each lap point.

    walls.py <port out dir> [--json <out.json>]

line.py calls `runoff` behind `--walls` and writes the result into the line file as `runoff`, one
[inside, outside] pair per lap point (inside = the right of the driving direction, the order of `widths`), in metres
from the track limit, 0 to 20 (stock lines store m_offTrackData from the edge, capped at 20; 0 is a wall at the edge).

Everything is port-export's output in glTF space (metres, +Y up): racing.json (the AI gates: racing line point, unit
lateral with +lateral the right, track limit offsets), track.glb (the default scene only: what the track places) and
substitutions.json (the stock placements, whose meshes never ship, as boxes from their bounds and matrix). Names and
racing.json's run_off can't be trusted across creators (converter names on Sviter's tracks, run_off = limit + 0.3 or
0.5), so the test is geometric: a horizontal ray leaves each lap point's racing line point 0.5 m above it along the
lateral, either way, and the first near-vertical triangle (|normal.y| < 0.5) it meets past the track limit is the
wall. A node whose placed geometry is under 0.2 m tall (kerbs, markings) is no wall, nor is a material port-export
marks as not drawn (the rain blockers). The stock placements count when their role is a barrier, a wall, a fence or a
trackside board; cones, trees, stands and the rest don't. No wall within 20 m of the limit gives 20.

Needs numpy (on f1m-build: /opt/blender/4.2/python/bin/python3.11).
"""

import argparse
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glb  # noqa: E402

CAP = 20.0
RISE = 0.5
STEEP = 0.5
LOW = 0.2
INSIDE = 1.0
CELL = 16.0
BIG = 400
ROLES = {'tecpro barrier', 'armco barrier', 'tyre wall', 'safety wall', 'concrete wall', 'pit wall', 'fence',
         'advert board'}
DTYPES = {5120: 'i1', 5121: 'u1', 5122: 'i2', 5123: 'u2', 5125: 'u4', 5126: 'f4'}
BOX_FACES = ((0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3))


def array(np, doc, binary, index):
    a = doc['accessors'][index]
    dt = DTYPES[a['componentType']]
    width = glb.WIDTH[a['type']]
    size = np.dtype(dt).itemsize
    v = doc['bufferViews'][a['bufferView']]
    start = v.get('byteOffset', 0) + a.get('byteOffset', 0)
    stride = v.get('byteStride') or size * width
    count = a['count']
    raw = np.frombuffer(binary, dtype=np.uint8, count=(count - 1) * stride + size * width, offset=start)
    rows = np.lib.stride_tricks.as_strided(raw, shape=(count, size * width), strides=(stride, 1))
    return np.ascontiguousarray(rows).view('<' + dt).reshape(count, width)


def hidden(doc, prim):
    m = prim.get('material')
    return m is not None and doc['materials'][m].get('extras', {}).get('drawn') is False


def mesh_triangles(np, doc, binary):
    """The near-vertical triangles of every node the default scene places, world space, (n, 3, 3)."""
    local = {}
    out = []
    for n, world in glb.world_nodes(doc):
        node = doc['nodes'][n]
        if 'mesh' not in node:
            continue
        if node['mesh'] not in local:
            tris = []
            for prim in doc['meshes'][node['mesh']]['primitives']:
                if prim.get('mode', 4) != 4 or 'POSITION' not in prim['attributes'] or hidden(doc, prim):
                    continue
                pos = array(np, doc, binary, prim['attributes']['POSITION'])[:, :3].astype(np.float64)
                if 'indices' in prim:
                    idx = array(np, doc, binary, prim['indices']).reshape(-1).astype(np.int64)
                else:
                    idx = np.arange(len(pos))
                idx = idx[:len(idx) - len(idx) % 3].reshape(-1, 3)
                if len(idx):
                    tris.append(pos[idx])
            local[node['mesh']] = np.concatenate(tris) if tris else None
        tris = local[node['mesh']]
        if tris is None:
            continue
        m = np.array(world, dtype=np.float64)
        w = tris @ m[:3, :3].T + m[:3, 3]
        ys = w[:, :, 1]
        if ys.max() - ys.min() < LOW:
            continue
        out.append(w)
    return steep(np, np.concatenate(out)) if out else np.zeros((0, 3, 3))


def box_triangles(np, placements):
    """The faces of the stock barrier placements' boxes, world space, (n, 3, 3)."""
    out = []
    for p in placements:
        if p.get('role') not in ROLES or 'bounds' not in p or 'matrix' not in p:
            continue
        lo, hi = p['bounds']['min'], p['bounds']['max']
        if hi[1] - lo[1] < LOW:
            continue
        m = np.array(p['matrix'], dtype=np.float64).reshape(4, 4).T
        corners = np.array([[x, y, z] for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])])
        c = corners @ m[:3, :3].T + m[:3, 3]
        for a, b, d, e in BOX_FACES:
            out.append([c[a], c[b], c[d]])
            out.append([c[a], c[d], c[e]])
    return steep(np, np.array(out, dtype=np.float64)) if out else np.zeros((0, 3, 3))


def steep(np, tris):
    n = np.cross(tris[:, 1] - tris[:, 0], tris[:, 2] - tris[:, 0])
    length = np.linalg.norm(n, axis=1)
    ok = (length > 1e-9) & (np.abs(n[:, 1]) < STEEP * np.maximum(length, 1e-12))
    return tris[ok]


class Grid:
    """The triangles by the CELL-sized squares of the ground plane their footprint touches."""

    def __init__(self, np, tris):
        self.np, self.tris = np, tris
        xz = tris[:, :, [0, 2]]
        lo = np.floor(xz.min(axis=1) / CELL).astype(np.int64)
        hi = np.floor(xz.max(axis=1) / CELL).astype(np.int64)
        span = hi - lo + 1
        count = span[:, 0] * span[:, 1]
        keep = np.nonzero(count <= BIG)[0]
        tri = np.repeat(keep, count[keep])
        first = np.repeat(np.cumsum(count[keep]) - count[keep], count[keep])
        k = np.arange(len(tri)) - first
        cx = lo[tri, 0] + k // span[tri, 1]
        cz = lo[tri, 1] + k % span[tri, 1]
        order = np.lexsort((cz, cx))
        cx, cz, self.order = cx[order], cz[order], tri[order]
        keys = np.stack([cx, cz], axis=1)
        if len(keys):
            uniq, start, n = np.unique(keys, axis=0, return_index=True, return_counts=True)
        else:
            uniq, start, n = keys, np.zeros(0, np.int64), np.zeros(0, np.int64)
        self.cells = {(int(a), int(b)): (int(s), int(c)) for (a, b), s, c in zip(uniq, start, n)}

    def along(self, origin, direction, reach):
        cells = set()
        for k in range(int(reach / (CELL / 2)) + 2):
            q = origin + direction * min(reach, k * CELL / 2)
            cx, cz = math.floor(q[0] / CELL), math.floor(q[1] / CELL)
            cells.update((cx + dx, cz + dz) for dx in (-1, 0, 1) for dz in (-1, 0, 1))
        found = [self.order[s:s + c] for s, c in (self.cells[c] for c in cells if c in self.cells)]
        return self.np.unique(self.np.concatenate(found)) if found else None

    def hit(self, origin, height, direction, near, reach):
        """The distance along the horizontal ray to the first triangle between near and reach, or None."""
        np = self.np
        cand = self.along(origin, direction, reach)
        if cand is None:
            return None
        t = self.tris[cand]
        o = np.array([origin[0], height, origin[1]])
        d = np.array([direction[0], 0.0, direction[1]])
        e1, e2 = t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]
        p = np.cross(d, e2)
        det = np.einsum('ij,ij->i', e1, p)
        ok = np.abs(det) > 1e-12
        inv = np.where(ok, 1.0 / np.where(ok, det, 1.0), 0.0)
        s = o - t[:, 0]
        u = np.einsum('ij,ij->i', s, p) * inv
        q = np.cross(s, e1)
        v = (q @ d) * inv
        dist = np.einsum('ij,ij->i', e2, q) * inv
        ok &= (u >= 0) & (v >= 0) & (u + v <= 1) & (dist > near) & (dist < reach)
        return float(dist[ok].min()) if ok.any() else None


def runoff(racing, track_glb, substitutions):
    """[inside, outside] run-off per lap point of racing.json's ai_line.track_route, in metres from the limit."""
    import numpy as np
    doc, binary = glb.read(track_glb)
    placements = []
    if os.path.exists(substitutions):
        with open(substitutions) as f:
            placements = json.load(f)['placements']
    tris = np.concatenate([mesh_triangles(np, doc, binary), box_triangles(np, placements)])
    grid = Grid(np, tris)
    ai = racing['ai_line']
    gates = {g['id']: g for g in ai['gates']}
    route = ai['track_route']
    out = []
    for gid, point in zip(route['gates'], route['racing_line']):
        g = gates[gid]
        lateral = np.array([g['lateral'][0], g['lateral'][2]], dtype=np.float64)
        lateral /= np.linalg.norm(lateral) or 1.0
        origin = np.array([point[0], point[2]], dtype=np.float64)
        pair = []
        for sign, limit in ((1.0, abs(g['offsets']['right_track_limit'])),
                            (-1.0, abs(g['offsets']['left_track_limit']))):
            wall = grid.hit(origin, point[1] + RISE, lateral * sign, max(0.0, limit - INSIDE), limit + CAP)
            pair.append(round(CAP if wall is None else min(CAP, max(0.0, wall - limit)), 2))
        out.append(pair)
    return out, len(tris)


def summary(pairs):
    lines = []
    for k, side in enumerate(('inside', 'outside')):
        v = sorted(p[k] for p in pairs)
        lines.append(f'{side} p10 {v[len(v) // 10]:.1f} median {v[len(v) // 2]:.1f} p90 {v[len(v) * 9 // 10]:.1f} m, '
                     f'{sum(x >= CAP for x in v)} capped, {sum(x <= 0 for x in v)} at the edge')
    return '; '.join(lines)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('port')
    ap.add_argument('--json')
    a = ap.parse_args()
    with open(os.path.join(a.port, 'racing.json')) as f:
        racing = json.load(f)
    pairs, n = runoff(racing, os.path.join(a.port, 'track.glb'), os.path.join(a.port, 'substitutions.json'))
    print(f'{a.port}: {len(pairs)} lap points against {n} wall triangles; {summary(pairs)}')
    if a.json:
        with open(a.json, 'w') as f:
            json.dump({'runoff': pairs}, f, separators=(',', ':'))
            f.write('\n')


if __name__ == '__main__':
    main()
