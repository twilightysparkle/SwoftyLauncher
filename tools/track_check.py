"""Offline checker for the content of an F1 25 track ERP (collision, TrackSpace, TSD, AI racing line, pit).

    python3 tools/track_check.py <track.erp | addon.swoftyaddon> [--ref <stock track.erp>] [--json]

The launcher build already stops on a racing line that breaks the AISplineData list rules (seven lists, link and line
gate ids, corner start at gate 0, waypoints per gate). This tool checks what the build does not read: the collision
(TRN~ JPAK of VCQTC tiles), the TrackSpace spline and its TSQuadTree, the track space data (TS, the reset and legal
volumes), and how the racing line, the volumes, the pit boxes and the pit markup fit together.

Every check names its evidence:
  in game    a track that broke the rule crashed or misbehaved in game, and the same track with only this fixed did not
  stock      every stock track keeps the rule (measured on the stock ERPs); breaking it has not been seen in game yet
  code       read from the game's code, not proven with a fixed copy of the same track in game
  advisory   a limit a modder chose, not measured in the game

--ref gives the stock ERP of the slot the track was built on: rules the stock file itself breaks are then reported but
not failed, and the tile size rule only judges tiles that differ from the stock ones.

Exit code 1 when a check FAILs. Needs numpy; zstandard if installed, else the zstd command.
"""
import argparse, hashlib, json, math, os, re, struct, subprocess, sys, tempfile, zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import erp  # noqa: E402

import numpy as np  # noqa: E402

ZSTD_MAGIC = b'\x28\xb5\x2f\xfd'
try:
    import zstandard
    _dz = zstandard.ZstdDecompressor()

    def unzstd(b, size):
        return _dz.decompress(b, max_output_size=size)
except ImportError:
    def unzstd(b, size):
        return subprocess.run(['zstd', '-dc'], input=b, capture_output=True, check=True).stdout


class Archive:
    def __init__(self, path):
        self.path = path
        self.meta, self.res = erp.parse(path)

    def of_type(self, rtype):
        return [r for r in self.res if r[1] == rtype]

    def fragments(self, r):
        out = []
        with open(self.path, 'rb') as f:
            for fn, off, size, flags, comp, packed in r[3]:
                f.seek(self.meta['data_off'] + off)
                b = f.read(packed)
                out.append(unzstd(b, size) if b[:4] == ZSTD_MAGIC else b)
        return out

    def md5_ok(self, r, frags):
        return hashlib.md5(b''.join(frags)).hexdigest() == r[4]


# ------------------------------------------------------------------ binary XML (bxml)
class Node:
    __slots__ = ('name', 'attrs', 'children', 'text')

    def __init__(self, name, attrs=None, children=None, text=None):
        self.name, self.attrs, self.children, self.text = name, attrs or {}, children or [], text

    def child(self, name):
        return next((c for c in self.children if c.name == name), None)


def bxml(data):
    if data[:5] not in (b'\x00BXML', b'\x01BXML'):
        raise ValueError('not bxml')
    e = '<' if data[0] == 1 else '>'

    def cstr(p):
        q = data.index(0, p)
        return data[p:q].decode('utf-8', 'surrogateescape'), q + 1

    def rec(p):
        typ = data[p + 2]
        ac = struct.unpack_from(e + 'h', data, p + 4)[0]
        p += 6
        if typ == 5:
            return None, p
        if typ == 1:
            s, p = cstr(p)
            return Node('#text', text=s), p
        if typ != 0:
            raise ValueError(f'bxml node type {typ} at {p - 6}')
        name, p = cstr(p)
        attrs = {}
        for _ in range(ac):
            k, p = cstr(p)
            v, p = cstr(p)
            attrs[k] = v
        ch = []
        while True:
            c, p = rec(p)
            if c is None:
                break
            ch.append(c)
        return Node(name, attrs, ch), p
    return rec(5)[0]


def vec(s):
    return np.array([float(v) for v in s.replace(',', ' ').split()], float)


LARGEST_GATE_NUMBER = 1_000_000.0


def unusable(s):
    text = s.strip().lower()
    if any(mark in text for mark in ('nan', 'inf', '#')):
        return True
    try:
        return not abs(float(text)) <= LARGEST_GATE_NUMBER
    except ValueError:
        return False


def bad_gate_numbers(root):
    """one line per gate of an AISplineData document with a position, normal or waypoint length the game can't use"""
    gates = root.child('gates')
    out = []
    for g in gates.children if gates else []:
        values = [(f'{part} {axis}', g.child(part).attrs.get(axis)) for part in ('position', 'normal') if g.child(part)
                  for axis in 'xyz']
        waypoints = g.child('waypoints')
        values += [(f'waypoint {w.attrs.get("id")} length', w.attrs.get('length'))
                   for w in (waypoints.children if waypoints else [])]
        bad = next(((what, v) for what, v in values if v is not None and unusable(v)), None)
        if bad:
            out.append(f'gate {g.attrs.get("id")} {bad[0]} "{bad[1]}"')
    return out


# ------------------------------------------------------------------ collision: JPAK of VCQTC tiles
def jpak(data):
    if data[:4] != b'JPAK':
        raise ValueError('TRN~ is not a JPAK')
    count = struct.unpack_from('<I', data, 8)[0]
    ents = []
    for i in range(count):
        o = 16 + 32 * i
        name_off, size, data_off, stored = struct.unpack_from('<4I', data, o + 16)
        name = data[name_off:data.index(0, name_off)].decode('utf-8', 'replace')
        ents.append((name, data[o:o + 16], name_off, data[data_off:data_off + stored]))
    names_start = min((e[2] for e in ents), default=len(data))
    return ents, names_start


def tile_path(name):
    if not (name.startswith('qt_') and name.endswith('.vcqtc')):
        return None
    parts = tuple(name[3:-6].split('_'))
    if not parts or any(p not in ('00', '01', '10', '11') for p in parts):
        return None
    return parts


class Tile:
    """VCQTC tile: header, 16-byte vertices (xyz float + 4 bytes), 2-byte quadtree nodes, 4-byte triangles, leaf records."""

    def __init__(self, name, d):
        self.name = name
        self.version = struct.unpack_from('<I', d, 0)[0]
        ntri, nvert, nmat, voff = struct.unpack_from('<4I', d, 0x1c)
        noff = struct.unpack_from('<I', d, 0x30)[0]
        toff, _, roff, _ = struct.unpack_from('<4I', d, 0x38)
        self.ntri, self.nvert, self.nmat = ntri, nvert, nmat
        if noff - voff != nvert * 16:
            raise ValueError(f'vertex block {noff - voff} B for {nvert} vertices')
        vb = np.frombuffer(d, np.uint8, nvert * 16, voff).reshape(nvert, 16)
        self.V = vb[:, :12].copy().view('<f4').reshape(nvert, 3).astype(float)
        tb = np.frombuffer(d, np.uint8, ntri * 4, toff).reshape(ntri, 4).astype(np.int64)
        v0 = tb[:, 1] | ((tb[:, 0] & 3) << 8)
        self.T = np.stack([v0, v0 + tb[:, 2], v0 + tb[:, 3]], 1)
        self.mat = (tb[:, 0] >> 2) & 7
        self.bmin = struct.unpack_from('<3f', d, 4)
        self.bmax = struct.unpack_from('<3f', d, 16)
        self.nodes = []                       # (leaf, value): child index of an inner node, record offset of a leaf
        refs = set()
        step = 1 if self.version == OLDER_TILE else 4        # an older tile points at its leaf in bytes
        for i in range((toff - noff) // 2):
            a, b = d[noff + 2 * i], d[noff + 2 * i + 1]
            val = ((a << 8) | b) & 0x7fff
            if a & 0x80:
                self.nodes.append((True, None if a == 0xff and b == 0xff else val * step))
                if not (a == 0xff and b == 0xff):
                    refs.add(val * step)
            else:
                self.nodes.append((False, val))
        self.leaves = []                      # (h0, tri count, ground count, triangle ids)
        self.records = {}                     # record offset -> (h0, h1, ground count, triangle ids, aux bytes)
        if self.version == OLDER_TILE:
            for off in sorted(refs):
                ids = older_leaf_ids(d, roff + off)
                self.leaves.append((0, len(ids), 0, ids))
        elif self.version == NEWER_TILE:
            for off in sorted(refs):
                p = roff + off
                h0, h1 = struct.unpack_from('<HH', d, p)
                n1, n2 = d[p + 4], d[p + 5]
                ids = struct.unpack_from('<' + 'H' * n1, d, p + 6)
                q = (p + 6 + 2 * n1 + 3) & ~3
                self.leaves.append((h0, n1, n2, ids))
                self.records[off] = (h0, h1, n2, ids, d[q:q + 4 * n1])

    def problems(self):
        out = []
        if self.nmat > 8:
            out.append('more than 8 materials')
        if not np.isfinite(self.V).all():
            out.append('non-finite vertex')
        if len(self.T) and self.T.max() >= self.nvert:
            out.append('triangle vertex index past the vertex list')
        if len(self.mat) and self.mat.max() >= self.nmat:
            out.append('triangle material past the material list')
        if any(i >= self.ntri for lf in self.leaves for i in lf[3]):
            out.append('leaf points past the triangle list')
        return out

    def unread(self):
        """Why the triangles the game collides with can't be told from this tile, None when they can."""
        if self.version not in (OLDER_TILE, NEWER_TILE):
            return f'tile version {self.version:#x} is not known'
        if len(self.T) and self.T.max() >= self.nvert:
            return 'triangle vertex index past the vertex list'
        if any(i >= self.ntri for lf in self.leaves for i in lf[3]):
            return 'leaf points past the triangle list'
        if not np.isfinite(self.referenced()).all():
            return 'a vertex of its triangles is not a finite number'
        return None

    def referenced(self):
        ids = sorted({i for lf in self.leaves for i in lf[3] if i < self.ntri})
        return self.V[self.T[ids]] if ids else np.zeros((0, 3, 3))


OLDER_TILE, NEWER_TILE = 0x20002, 0x20004


def older_leaf_ids(d, p):
    """Triangle ids of the leaf at p of an older tile: a big-endian first id, then one step per byte up to 0xff, where
    0xfe adds to the next step instead of ending one."""
    i = struct.unpack_from('>H', d, p)[0]
    ids, end = [i], d.find(0xff, p + 2)
    if end < 0:
        raise ValueError('a leaf list without an end')
    for by in d[p + 2:end]:
        i += by
        if by != 0xfe:
            ids.append(i)
    return tuple(ids)


# ------------------------------------------------------------------ VCQTC leaf records (word, class order, aux)
# The game's writer (Ne_MoverCollision_BuildMoverShapes 0x1440caa60) and reader (Ne_VcqtcTile_QueryLeaf 0x1441042b0) agree
# on one formula; it reproduces every leaf record of the 29 stock tracks byte for byte (1 528 957 leaf words, 19 664 122 aux
# entries). Leaf record = u16 H0 | u16 H1 | u8 count | u8 ground count | u16 ids (0xFFFF to 4-byte alignment) | 4 aux bytes per id.
#   word w = tall << 26 | ((tA - tN) & 0x7FF) << 15 | (0x4001 + tA) & 0x7FFF   (H0 = low half, H1 = high half)
#   tA = trunc(f32(50 * highest y of the leaf's triangles)), tN = the same without tall walls (= tA when all are tall walls)
#   ids: ground, then wall, then tall wall. Ground: normal y >= 0.25 or height <= 0.335 m; tall wall: |normal y| < 0.05 and
#   height > 4 m; wall: the rest.
#   aux = the triangle's XZ box in the leaf rect: trunc((1/half) * (v - centre) * [-127, -127, 127, 127] + 1000) - 1001 in f32,
#   clamped to -128..126, stored [min x, min z, max x, max z]. The leaf rect halves the tile box per level in f32 (child bit 0
#   = upper x half, bit 1 = lower z half).
# The reader skips a leaf when the query point is above (H0 & 0x7FFF - 0x4000) / 50 m: a word too low lets a car fall through
# the leaf, an aux box too small hides the triangle in part of the leaf.
LEAF_K = np.array([-127, -127, 127, 127], np.float32)


def tri_classes(P):
    """0 ground, 1 wall, 2 tall wall for triangles P[n, 3, 3] (f32 positions, stored vertex order)."""
    P = P.astype(np.float64)
    n = np.cross(P[:, 1] - P[:, 0], P[:, 2] - P[:, 0])
    ln = np.linalg.norm(n, axis=1)
    ny = n[:, 1] / np.where(ln > 0, ln, 1.0)
    h = P[:, :, 1].max(1) - P[:, :, 1].min(1)
    ground = (ny >= 0.25) | (h <= 0.335)
    tall = ~ground & (np.abs(ny) < 0.05) & (h > 4)
    return np.where(ground, 0, np.where(tall, 2, 1))


def leaf_word(ymax, cls):
    """(H0, H1) of one leaf from the triangles' highest y (f32) and classes."""
    a = float(ymax.max())
    rest = ymax[cls != 2]
    n = float(rest.max()) if len(rest) else a
    ta, tn = int(np.float32(50 * a)), int(np.float32(50 * n))
    w = int((cls == 2).sum()) << 26 | ((ta - tn) & 0x7ff) << 15 | (0x4001 + ta) & 0x7fff
    return w & 0xffff, w >> 16 & 0xffff


def node_rects(tl):
    """{node: (min xz, max xz)} in f32, the root is the tile box."""
    f = np.float32
    out = {0: (np.array([tl.bmin[0], tl.bmin[2]], f), np.array([tl.bmax[0], tl.bmax[2]], f))}
    stack = [0]
    while stack:
        i = stack.pop()
        leaf, val = tl.nodes[i]
        if leaf:
            continue
        mn, mx = out[i]
        for s in range(4):
            if val + s >= len(tl.nodes):
                break
            a, b = mn.copy(), mx.copy()
            h = f((b[0] - a[0]) * f(0.5))
            if s & 1:
                a[0] = f(a[0] + h)
            else:
                b[0] = f(b[0] - h)
            h = f((b[1] - a[1]) * f(0.5))
            if s & 2:
                b[1] = f(b[1] - h)
            else:
                a[1] = f(a[1] + h)
            out[val + s] = (a, b)
            stack.append(val + s)
    return out


def aux_boxes(P, mn, mx):
    """Aux bytes [n, 4] of triangles P[n, 3, 3] in the leaf rect mn/mx (f32 [x, z]), as the game writes them."""
    f = np.float32
    mn4 = np.array([mn[0], mn[1], mn[0], mn[1]], f)
    mx4 = np.array([mx[0], mx[1], mx[0], mx[1]], f)
    half = ((mx4 - mn4) * f(0.5)).astype(f)
    c = (mn4 + half).astype(f)
    with np.errstate(divide='ignore', invalid='ignore', over='ignore'):
        r = (f(1.0) / half).astype(f)
        hi, lo = P.max(1), P.min(1)
        v = np.stack([hi[:, 0], hi[:, 2], lo[:, 0], lo[:, 2]], 1).astype(f)
        x = ((r * (v - c)).astype(f) * LEAF_K).astype(f) + f(1000.0)
        x = np.nan_to_num(x.astype(f), nan=1000.0, posinf=2000.0, neginf=0.0)
    i = np.clip(np.trunc(x).astype(np.int64) - 1001, -128, 126) & 255
    return i[:, [2, 3, 0, 1]].astype(np.uint8)


def leaf_findings(tl):
    """Leaves of a tile whose record differs from the game formula: [(node, what)]."""
    if tl.version != 131076 or not tl.records:
        return []
    P = tl.V[tl.T].astype(np.float32)
    cls = tri_classes(P)
    ymax = P[:, :, 1].max(1)
    rects = node_rects(tl)
    out = []
    for node, (leaf, off) in enumerate(tl.nodes):
        if not leaf or off is None or node not in rects or off not in tl.records:
            continue
        h0, h1, ground, ids, aux = tl.records[off]
        ids = np.array(ids, np.int64)
        if not len(ids) or ids.max() >= len(P):
            continue
        k = cls[ids]
        if (np.diff(k) < 0).any() or ground != int((k == 0).sum()):
            out.append((node, 'class order'))
        if (h0, h1) != leaf_word(ymax[ids], k):
            out.append((node, 'word'))
        if aux != aux_boxes(P[ids], *rects[node]).tobytes():
            out.append((node, 'aux'))
    return out


# ------------------------------------------------------------------ TrackSpace / TSQuadTree
def catmull_uniform(P, u):
    n = len(P)
    i = np.floor(u).astype(int)
    t = (u - i)[:, None]
    p0, p1, p2, p3 = P[(i - 1) % n], P[i % n], P[(i + 1) % n], P[(i + 2) % n]
    m1, m2 = .5 * (p2 - p0), .5 * (p3 - p1)
    return (2 * t**3 - 3 * t**2 + 1) * p1 + (t**3 - 2 * t**2 + t) * m1 + (-2 * t**3 + 3 * t**2) * p2 + (t**3 - t**2) * m2


def catmull_centripetal(P, t):
    """closed centripetal Catmull-Rom through P at parameters t in [0, n)"""
    n = len(P)
    i = np.floor(t).astype(int) % n
    u = (t - np.floor(t))[:, None]
    p0, p1, p2, p3 = P[(i - 1) % n], P[i], P[(i + 1) % n], P[(i + 2) % n]

    def tj(a, b):
        return np.maximum(np.linalg.norm(b - a, axis=1, keepdims=True) ** 0.5, 1e-6)
    t1 = tj(p0, p1)
    t2 = t1 + tj(p1, p2)
    t3 = t2 + tj(p2, p3)
    tt = t1 + u * (t2 - t1)
    a1 = (t1 - tt) / t1 * p0 + tt / t1 * p1
    a2 = (t2 - tt) / (t2 - t1) * p1 + (tt - t1) / (t2 - t1) * p2
    a3 = (t3 - tt) / (t3 - t2) * p2 + (tt - t2) / (t3 - t2) * p3
    b1 = (t2 - tt) / t2 * a1 + tt / t2 * a2
    b2 = (t3 - tt) / (t3 - t1) * a2 + (tt - t1) / (t3 - t1) * a3
    return (t2 - tt) / (t2 - t1) * b1 + (tt - t1) / (t2 - t1) * b2


def parse_tsqt(raw):
    npnt, nn = struct.unpack_from('<II', raw, 24)
    pts = np.frombuffer(raw, '<f4', npnt * 3, 32).reshape(npnt, 3).astype(float)
    o = 32 + npnt * 12
    if raw[o:o + 4] != b'QT02':
        raise ValueError('TSQuadTree without QT02 tag')
    o += 4
    nodes = []
    for i in range(nn):
        a = struct.unpack_from('<4H', raw, o + 16 * i)
        if a[0] == 0 and a[1] <= 12:
            nodes.append(('L', tuple(raw[o + 16 * i + 4:o + 16 * i + 4 + a[1]])))
        else:
            nodes.append(('N', a, struct.unpack_from('<2f', raw, o + 16 * i + 8)))
    return pts, nodes


# ------------------------------------------------------------------ world object layers (spawn markers, pit boxes)
H_NAME, H_OVERRIDES, H_TRANSFORM, H_RENDER = 0x8d39bde6, 0xfdcc4eca, 0xbfed4308, 0x8285e8fa


def layer_instances(raw):
    """[(instance name, position xyz, is a model)] of a WOInstances layer: names from !sbi, matrices from !vbimat4,
    through the WorldObject transform override of each !ili instance; 'is a model' = the overrides carry a render block"""
    def attrs(off):
        if off + 8 > len(raw) or raw[off:off + 4] != b'!idi':
            return []
        c = struct.unpack_from('<I', raw, off + 4)[0] & 0xffffff
        return [struct.unpack_from('<III', raw, off + 8 + 12 * i) for i in range(c)] if off + 8 + 12 * c <= len(raw) else []
    j = raw.find(b'!sbi')
    strings = {}
    if j >= 0:
        n = struct.unpack_from('<I', raw, j + 4)[0]
        p = start = j + 8
        end = min(len(raw), p + n)
        while p < end:
            rel, ln = p - start, raw[p]
            p += 1
            strings[rel] = raw[p:p + ln].decode('utf-8', 'replace')
            p += ln
            if p < end and raw[p] == 0:
                p += 1
    j = raw.find(b'!vbimat4')
    if j < 0:
        return []
    cnt, stride = struct.unpack_from('<II', raw, j + 8)
    if stride != 64:
        return []
    M = np.frombuffer(raw, '<f4', cnt * 16, j + 16).reshape(cnt, 4, 4)
    j = raw.find(b'!ili')
    if j < 0:
        return []
    out = []
    for i in range(struct.unpack_from('<I', raw, j + 4)[0]):
        name, ov = '', None
        for _a, b, h in attrs(struct.unpack_from('<I', raw, j + 8 + 4 * i)[0] & 0x7fffffff):
            if h == H_NAME:
                name = strings.get(b, '')
            elif h == H_OVERRIDES:
                ov = b
        if ov is None or not ov & 0x80000000:
            continue
        oa = attrs(ov & 0x7fffffff)
        tr = next((b for _a, b, h in oa if h == H_TRANSFORM), None)
        model = any(h == H_RENDER for _a, _b, h in oa)
        if tr is None or not tr & 0x80000000:
            continue
        va = attrs(tr & 0x7fffffff)
        ti = va[0][1] & 0xffffff if va else -1
        if 0 <= ti < cnt:
            out.append((name.split('$')[-1], M[ti, 3, :3].astype(float), model))
    return out


# ------------------------------------------------------------------ the track
class Track:
    def __init__(self, path):
        self.a = Archive(path)
        self.md5_bad = []
        self._cache = {}

    def one(self, rtype):
        if rtype not in self._cache:
            rs = self.a.of_type(rtype)
            if not rs:
                self._cache[rtype] = None
            else:
                fr = self.a.fragments(rs[0])
                if not self.a.md5_ok(rs[0], fr):
                    self.md5_bad.append(rs[0][0])
                self._cache[rtype] = fr
        return self._cache[rtype]

    def tiles(self):
        if 'tiles' not in self._cache:
            fr = self.one('TRN~')
            self._cache['tiles'] = jpak(fr[0]) if fr else None
        return self._cache['tiles']

    def trackspace(self):
        fr = self.one('TrackSpace')
        if not fr:
            return None
        root = bxml(fr[0])
        return {c.attrs.get('name'): np.array([vec(k.attrs['position'])[:3] for k in c.children])
                for c in root.children if c.name == 'TrackSpaceSpline' and c.children}

    def tsd(self):
        """{'main': [vol], 'pit': [vol]}, vol = (gate a, gate b), gate = 4x3 points point1..point4"""
        fr = self.one('TS')
        if not fr:
            return None
        root = next(bxml(f) for f in fr if f[1:5] == b'BXML')
        out = {}
        for lst in root.children:
            kind = lst.attrs.get('type')
            if kind in ('main', 'pit'):
                out[kind] = [tuple(np.array([vec(g.attrs[f'point{k}']) for k in range(1, 5)]) for g in v.children[0].children[:2])
                             for v in lst.children if v.children]
        return out

    def ai(self):
        if 'ai' not in self._cache:
            fr = self.one('AISplineData')
            if not fr:
                self._cache['ai'] = None
            else:
                root = bxml(fr[0])
                gates = root.child('gates').children
                P = np.array([[float(g.child('position').attrs[c]) for c in 'xyz'] for g in gates])
                N = np.array([[float(g.child('normal').attrs.get(c, 0)) for c in 'xyz'] if g.child('normal') else [0, 0, 0] for g in gates])
                names = [g.attrs.get('name', '').lower() for g in gates]
                pit = [i for i, n in enumerate(names) if 'pit' in n]
                if pit:
                    mc = min(pit)
                elif len(P) > 2:
                    mc = int(np.argmax(np.linalg.norm(np.diff(P[:, [0, 2]], axis=0), axis=1)) + 1)
                else:
                    mc = len(P)
                lines = {c.name: [int(x.attrs['gate_id']) for x in c.children if 'gate_id' in x.attrs]
                         for c in root.children if c.name.endswith('_lines')}
                self._cache['ai'] = dict(P=P, N=N, main=mc, lines=lines)
        return self._cache['ai']

    def layers(self):
        for r in self.a.of_type('WOInstances'):
            name = r[0].rsplit('/', 1)[-1]
            try:
                yield name, layer_instances(self.a.fragments(r)[0])
            except (ValueError, struct.error, IndexError):
                continue

    def markup(self):
        fr = self.one('TM')
        if not fr:
            return None
        tm = bxml(fr[0])
        return {el.attrs['Name']: el.attrs for el in tm.children[0].children if el.name == 'MarkupElement' and 'Name' in el.attrs}


# ------------------------------------------------------------------ checks
RESULTS = []


def report(code, status, evidence, title, detail):
    RESULTS.append(dict(code=code, status=status, evidence=evidence, title=title, detail=detail))


def skip(code, evidence, title, why):
    report(code, 'SKIP', evidence, title, why)


MAX_TILE_TRIS, MAX_TILE_VERTS, MAX_TILES = 1121, 706, 1900   # stock maxima (Bahrain 1121 triangles, one stock tile 706 vertices)


# The game rebuilds the leaf list of an older tile (version 0x20002) as it loads: per leaf 6 bytes, 2 per triangle, padding
# to 4 bytes, 4 more per triangle. It keeps a leaf's start in 15 bits of 4-byte steps (all bits set = empty leaf) and its
# triangle count in one byte, without a check (Ne_MoverCollision_BuildMoverShapes, Ne_VcqtcTile_QueryLeaf).
LIST_BYTES, LEAF_TRIS = 0x8000 * 4, 255


def older_leaf_list(d):
    """(bytes of the rebuilt list, leaves the game can't point to, largest leaf) of an older tile, None for other tiles."""
    if struct.unpack_from('<I', d, 0)[0] != OLDER_TILE:
        return None
    noff, toff, roff = (struct.unpack_from('<I', d, o)[0] for o in (0x30, 0x38, 0x40))
    size = lost = most = 0
    for i in range(noff, toff - 1, 2):
        a, b = d[i], d[i + 1]
        if not a & 0x80 or a == b == 0xff:
            continue
        p = roff + ((a & 0x7f) << 8 | b) + 2
        steps = d[p:d.index(0xff, p)]
        n = 1 + len(steps) - steps.count(0xfe)
        lost += size >= LIST_BYTES - 4
        most = max(most, n)
        size += (6 + 2 * n + 3) // 4 * 4 + 4 * n
    return size, lost, most


def check_collision(t, ref):
    title = 'collision tiles'
    j = t.tiles()
    if j is None:
        return skip('K0', 'stock', title, 'no TRN~ resource')
    ents, names_start = j
    names = [e[0] for e in ents]
    rj = ref.tiles() if ref else None
    rnames = [e[0] for e in rj[0]] if rj else None
    src = {e[0]: e[3] for e in rj[0]} if rj else {}

    def relaxed(ok_ref):           # a rule the stock file itself breaks is informational
        return 'FAIL' if ok_ref else 'WARN'

    bad = [n for n in names if n.startswith('qt_') and n.endswith('.vcqtc') and tile_path(n) is None]
    rbad = rnames is not None and any(n.startswith('qt_') and tile_path(n) is None for n in rnames if n.endswith('.vcqtc'))
    report('K0', relaxed(not rbad) if bad else 'PASS', 'stock', 'tile names are quadtree cells',
           f'{len(bad)} tile names that are not qt_<00|01|10|11>_...vcqtc: {bad[:4]}' if bad else f'{len(names)} entries')

    def conflicts(ns):
        seen, out = set(), []
        for n in ns:
            if tile_path(n) and n in seen:
                out.append((n, n))
            seen.add(n)
        paths = {tile_path(n): n for n in ns if tile_path(n)}
        out += [(paths[p[:k]], n) for p, n in paths.items() for k in range(1, len(p)) if p[:k] in paths]
        return out
    conf = conflicts(names)
    rconf = rnames is not None and bool(conflicts(rnames))
    report('K1', relaxed(not rconf) if conf else 'PASS', 'stock', 'no tile is a quadtree ancestor of another',
           f'{len(conf)} conflicts (ancestor, descendant): {conf[:3]}' if conf else 'none')

    def order(es, ns_start):
        ns = [e[0] for e in es]
        tiles_ = [n for n in ns if n != 'qtsign.vcqtc']
        first = not ns or ns[0] == 'qtsign.vcqtc' or 'qtsign.vcqtc' not in ns
        pool = not ns or struct.unpack_from('<I', es[0][1], 4)[0] + 1 == ns_start
        return first, tiles_ == sorted(tiles_), len(ns) == len(set(ns)), pool
    o = order(ents, names_start)
    ro = all(order(*rj)) if rj else True
    hard = o[0] and o[2] and o[3]           # stock Jeddah and Singapore keep their tiles unsorted and load: sorting is a WARN
    report('K3', 'PASS' if all(o) else relaxed(ro) if not hard else 'WARN', 'stock',
           'JPAK order: qtsign first, unique names, first entry u32@4 = name pool start - 1 (tiles sorted: most stock)',
           f'qtsign first {o[0]}, unique {o[2]}, pool field {o[3]}, sorted {o[1]}')
    report('KT', 'PASS' if len(names) <= MAX_TILES else 'WARN', 'advisory', f'tile count <= {MAX_TILES}',
           f'{len(names)} tiles (stock max seen: Silverstone 1042; {MAX_TILES} is a modder estimate, not measured)')

    broken, big, b15, parsed, leafbad, over, crowded, close, unread = [], [], [], {}, [], [], [], [], []
    for n, _pre, _no, d in ents:
        if n == 'qtsign.vcqtc':
            continue
        try:
            tl = Tile(n, d)
            older = older_leaf_list(d)
        except (ValueError, struct.error, IndexError) as exc:
            broken.append(f'{n}: {exc}')
            unread.append(f'{n}: {exc}')
            continue
        parsed[n] = tl
        why = tl.unread()
        if why:
            unread.append(f'{n}: {why}')
        pr = tl.problems()
        if pr:
            broken.append(f'{n}: {", ".join(pr)}')
        if older:
            size, lost, most = older
            if lost:
                over.append(f'{n} {size} B, {lost} leaves')
            elif size >= LIST_BYTES * 0.9:
                close.append(f'{n} {size} B')
            if most > LEAF_TRIS:
                crowded.append(f'{n} {most}')
        if src.get(n) == d:
            continue
        if tl.ntri > MAX_TILE_TRIS or tl.nvert > MAX_TILE_VERTS:
            big.append(f'{n} {tl.ntri}t/{tl.nvert}v')
        b15 += [n for h0, n1, n2, _ in tl.leaves if n1 == n2 and h0 & 0x8000]
        if not pr:
            leafbad += [(n, node, what) for node, what in leaf_findings(tl)]
    missing = f'{len(unread)} tiles cannot be read: {unread[:3]}' if unread else None

    def judged(code, status, evidence, title, detail):     # a tile that wasn't read can't have passed
        if missing and status == 'PASS':
            return skip(code, evidence, title, missing)
        report(code, status, evidence, title, detail)
    judged('KP', 'FAIL' if broken else 'PASS', 'stock', 'every tile parses, indices inside their lists',
           f'{len(broken)} broken tiles: {broken[:3]}' if broken else f'{len(parsed)} tiles parse')
    what = 'changed tiles' if ref else 'tiles'
    judged('K4', ('FAIL' if ref else 'WARN') if big else 'PASS', 'stock', f'tile size <= {MAX_TILE_TRIS} triangles / {MAX_TILE_VERTS} vertices (stock max)',
           f'{len(big)} {what} over: {big[:3]}' if big else f'all {what} within')
    judged('K7', 'FAIL' if b15 else 'PASS', 'stock', 'leaf header bit 15 only on wall leaves',
           f'{len(b15)} ground-only leaves with H0 bit 15: {b15[:3]}' if b15 else 'none')
    kinds = sorted({w for _, _, w in leafbad})
    judged('K8', 'FAIL' if leafbad else 'PASS', 'stock', 'leaf records follow the game formula (word, class order, aux box)',
           f'{len(leafbad)} leaves in {len({n for n, _, _ in leafbad})} {what} differ ({", ".join(kinds)}): '
           f'{[f"{n} node {i} {w}" for n, i, w in leafbad[:3]]}' if leafbad else f'all leaves of the {what} match')
    judged('K9', 'FAIL' if over else 'WARN' if close else 'PASS', 'code', f'older tiles (0x20002) rebuild to at most {LIST_BYTES} bytes',
           f'{len(over)} over, the game reads wrong triangles there, split them: {over}' if over else
           f'{len(close)} close to it: {close}' if close else 'none over or close')
    judged('K10', 'FAIL' if crowded else 'PASS', 'code', f'older tiles have at most {LEAF_TRIS} triangles in a leaf',
           f'{len(crowded)} over, collision can be missing there: {crowded}' if crowded else 'none over')
    t._cache['parsed_tiles'] = parsed
    t._cache['unread_tiles'] = missing


def check_trackspace(t):
    ts = t.trackspace()
    if not ts or 'maintrack' not in ts:
        skip('K5', 'stock', 'TrackSpace maintrack', 'no TrackSpace maintrack')
        return skip('K6', 'stock', 'TSQuadTree', 'no TrackSpace maintrack')
    K = ts['maintrack']
    d = np.diff(np.vstack([K, K[:1]]), axis=0)
    seg = np.linalg.norm(d, axis=1)
    h = np.arctan2(d[:, 2], d[:, 0])
    turn = np.degrees(np.abs((np.diff(np.r_[h, h[0]]) + np.pi) % (2 * np.pi) - np.pi))
    ratio = seg.max() / max(seg.min(), 1e-6)
    st = 'FAIL' if turn.max() > 90 or ratio > 10 else 'WARN' if turn.max() > 55 or ratio > 5.5 else 'PASS'
    report('K5', st, 'stock', 'TrackSpace knots: turn <= 55 deg, spacing max/min <= 5.5 (stock max 52.5 deg, 5.1)',
           f'{len(K)} knots, max turn {turn.max():.1f} deg at knot {int(np.argmax(turn))}, spacing {seg.min():.2f}-{seg.max():.2f} m')
    fr = t.one('TSQuadTree')
    if not fr:
        return skip('K6', 'stock', 'TSQuadTree', 'no TSQuadTree resource')
    try:
        pts, nodes = parse_tsqt(fr[0])
    except (ValueError, struct.error) as exc:
        return report('K6', 'FAIL', 'stock', 'TSQuadTree', f'unreadable: {exc}')
    D = catmull_uniform(K, np.arange(len(K) * 50) / 50)
    sd = np.r_[0, np.cumsum(np.linalg.norm(np.diff(D, axis=0), axis=1))]
    L = float(np.linalg.norm(np.diff(np.vstack([D, D[:1]]), axis=0), axis=1).sum())
    want = min(255, int(L // 15.1))
    arc = np.array([sd[int(np.argmin(np.linalg.norm(D - p, axis=1)))] for p in pts])
    qs = np.diff(np.r_[arc, arc[0] + L]) % L
    cv = float(qs.std() / max(qs.mean(), 1e-9))
    # lookup: from points on the spline the tree must reach a leaf holding the nearest TSQT point
    m = max(len(K) * 4, int(L * 0.5))
    miss = 0
    for q in catmull_uniform(K, np.arange(m) * len(K) / m):
        i = 0
        while nodes[i][0] == 'N':
            _, ch, (sx, sz) = nodes[i]
            i = ch[(2 if q[0] >= sx else 0) + (1 if q[2] >= sz else 0)]
        miss += int(np.argmin(np.linalg.norm((pts - q)[:, [0, 2]], axis=1))) not in nodes[i][1]
    stock_like = abs(len(pts) - want) <= 1 and cv <= 0.02
    # the lookup is what the game uses; point count / spacing only say whether the stock builder made it (a 25 km track with
    # spacing cv 0.13 and no lookup miss loads and races in game, Nordschleife addon 1.0.5)
    # a child is a u16 node index, so that is all a tree can reach; 400 is only what stock trees stay under
    st = 'FAIL' if miss or len(nodes) > 0x10000 else 'PASS' if stock_like and len(nodes) <= 400 else 'WARN'
    report('K6', st, 'stock', 'TSQuadTree finds the TrackSpace (lookup), built like stock',
           f'lookup misses {miss}/{m}, nodes {len(nodes)} (stock <= 400, at most 65536); points {len(pts)} (stock rule min(255, lap/15.1 m) = {want}), '
           f'spacing cv {cv:.3f} (stock <= 0.02); lap {L:.0f} m')


def legal_quads(tsd):
    Q = np.array([[a[1][[0, 2]], a[2][[0, 2]], b[2][[0, 2]], b[1][[0, 2]]] for kind in ('main', 'pit') for a, b in tsd.get(kind, [])])
    area = 0.5 * sum(Q[:, k, 0] * Q[:, (k + 1) % 4, 1] - Q[:, (k + 1) % 4, 0] * Q[:, k, 1] for k in range(4))
    return Q, np.where(area < 0, -1.0, 1.0)


def margins(q, Q, sg):
    """signed distance (positive inside) of points q (k,2) to the nearest-fitting legal quad"""
    best = np.full(len(q), -1e9)
    lo, hi = Q.min(1) - 40, Q.max(1) + 40
    for j in range(len(Q)):
        sel = np.flatnonzero((q[:, 0] >= lo[j, 0]) & (q[:, 0] <= hi[j, 0]) & (q[:, 1] >= lo[j, 1]) & (q[:, 1] <= hi[j, 1]))
        if not len(sel):
            continue
        m = np.full(len(sel), 1e9)
        for k in range(4):
            p, r = Q[j, k], Q[j, (k + 1) % 4]
            e = r - p
            ln = np.linalg.norm(e)
            if ln < 1e-6:
                continue
            m = np.minimum(m, sg[j] * (e[0] * (q[sel, 1] - p[1]) - e[1] * (q[sel, 0] - p[0])) / ln)
        best[sel] = np.maximum(best[sel], m)
    return best


def check_tsd(t):
    tsd = t.tsd()
    ai = t.ai()
    if not tsd or not tsd.get('main'):
        for c in ('K72', 'K40', 'K75'):
            skip(c, 'in game', 'TSD', 'no TS (track space data) resource')
        return
    A = np.array([v[0] for v in tsd['main']])          # gate a of each main volume, 4 points
    B = A[:, :, [0, 2]]
    c = B[:, 1:3].mean(1)
    L = np.linalg.norm(np.roll(c, -1, 0) - c, axis=1)
    g = np.degrees(np.arctan2(*(B[:, 3] - B[:, 0]).T[::-1]))
    turn = np.abs(((np.roll(g, -1) - g) + 180) % 360 - 180)
    prev = np.roll(turn, 1)
    f_ = np.flatnonzero((L > 150) & (prev > 45))
    w_ = [int(v) for v in np.flatnonzero((L > 135) & (prev > 30)) if v not in f_]
    fmt = lambda V: ', '.join(f'volume {v} {L[v]:.0f} m after a {prev[v]:.0f} deg turn' for v in list(V)[:5])  # noqa: E731
    report('K72', 'FAIL' if len(f_) else 'WARN' if w_ else 'PASS', 'in game', 'no long TSD volume right after a sharp turn',
           (f'{len(f_)} volumes > 150 m after > 45 deg: {fmt(f_)}; lap progress froze at such a volume (split it)' if len(f_) else
            f'{len(w_)} volumes > 135 m after > 30 deg (stock max 131 m): {fmt(w_)}' if w_ else f'{len(B)} main volumes'))

    if ai is None:
        skip('K40', 'stock', 'TSD sides', 'no AISplineData')
        return skip('K75', 'in game', 'racing line inside the legal volumes', 'no AISplineData')
    P = ai['P'][:ai['main']]
    # K40: point1 = left legal/reset edge seen in the AI driving direction (y up, x/z ground plane)
    dirs = np.roll(P, -1, 0) - P
    near = np.array([int(np.argmin(np.linalg.norm(P[:, [0, 2]] - x, axis=1))) for x in c])
    dv = dirs[near][:, [0, 2]]
    lat = B[:, 0] - c
    left = (dv[:, 0] * lat[:, 1] - dv[:, 1] * lat[:, 0]) > 0
    share = float(left.mean())
    report('K40', 'PASS' if share >= 0.9 else 'FAIL', 'in game', 'TSD points run left -> right of the driving direction',
           f'point1 on the left in {100 * share:.0f} % of {len(B)} main volumes (stock 100 %; mirrored sides disqualified the player)')

    # K75: every racing-line sample must lie in a legal quad (point2/point3 of main + pit volumes)
    Q, sg = legal_quads(tsd)
    tt = np.arange(0, len(P), 1 / 20)
    mg = margins(catmull_centripetal(P, tt)[:, [0, 2]], Q, sg)
    Pp = ai['P'][ai['main']:]
    Sp = np.array([Pp[i] + (Pp[i + 1] - Pp[i]) * f for i in range(len(Pp) - 1) for f in np.linspace(0, 1, 20, endpoint=False)]) if len(Pp) > 1 else np.zeros((0, 3))
    mgp = margins(Sp[:, [0, 2]], Q, sg) if len(Sp) else np.zeros(0)
    lo = float(min(mg.min(), mgp.min() if len(mgp) else 0.0))
    out = sorted({int(x) for x in tt[mg < -0.35]})
    det = (f'samples > 0.35 m outside every legal quad: main {int((mg < -0.35).sum())}/{len(mg)} near gates {out[:10]}, '
           f'pit {int((mgp < -0.35).sum())}/{len(mgp)}, worst {lo:.2f} m (stock worst -0.32 m; crashed in game at -6 m, loaded at -0.14 m)')
    report('K75', 'FAIL' if lo < -0.5 else 'WARN' if lo < -0.35 else 'PASS', 'in game',
           'racing line inside the TSD legal volumes (F1_25.exe+0x45f3daa at session start)',
           det if lo < -0.35 else f'{len(mg)} main + {len(mgp)} pit samples inside (worst {lo:.2f} m)')


def check_ai_numbers(t):
    lines = t.a.of_type('AISplineData')
    if not lines:
        skip('K83', 'in game', 'AI gate numbers', 'no AISplineData')
        return True
    bad = []
    for r in lines:
        name = r[0].rsplit('/', 1)[-1]
        bad += [f'{name}: {b}' for b in bad_gate_numbers(bxml(t.a.fragments(r)[0]))]
    report('K83', 'FAIL' if bad else 'PASS', 'in game', 'AI gate positions, normals and waypoint lengths are usable numbers',
           f'{len(bad)} gates: {bad[:4]}' if bad else f'all gates of {len(lines)} AI line(s)')
    return not bad


def check_ai(t):
    ai = t.ai()
    if ai is None:
        skip('KG', 'advisory', 'AI gate count', 'no AISplineData')
        return skip('K74', 'in game', 'corner spans', 'no AISplineData')
    n, mc = len(ai['P']), ai['main']
    report('KG', 'PASS' if n <= 2000 else 'WARN', 'advisory', 'AI gates <= 2000',
           f'{n} gates ({mc} lap, {n - mc} pit); stock 358-571, the largest seen racing in game is 1984 (Nordschleife addon 1.0.5)')
    ln = ai['lines']
    st, en, br = ln.get('corner_start_lines', []), ln.get('corner_end_lines', []), ln.get('brake_lines', [])
    bad = []
    outside = [f'{k} gate {v}' for k, L_ in (('start', st), ('end', en), ('brake', br)) for v in L_ if not 0 <= v < n]
    if outside:
        bad.append(f'{len(outside)} lines past the gates: {outside[:4]}')
    sm, em = [x for x in st if x < mc], [x for x in en if x < mc]
    if len(st) != len(en) and (len(sm) != len(em) or len(st) - len(sm) > len(en) - len(em)):
        bad.append(f'{len(st)} corner starts vs {len(en)} corner ends')
    if len(sm) == len(em) and len(st) - len(sm) <= len(en) - len(em):
        ep = sorted(x for x in en if x >= mc)
        sp = list(zip(sm, em))
        for a in sorted(x for x in st if x >= mc):       # pit lane: each start pairs with the first unused end after it
            b = next((x for x in ep if x > a), a)
            sp.append((a, b))
            if b in ep:
                ep.remove(b)
    else:
        sp = list(zip(st, en))
    mix = [s for s in sp if (s[0] < mc) != (s[1] < mc)]
    if mix:
        bad.append(f'{len(mix)} spans between lap and pit lane: {mix[:4]}')
    nob, emp, ov = [], [], []
    for main in (True, False):
        S = sorted(s for s in sp if (s[0] < mc) == main and (s[1] < mc) == main)
        Bm = [x for x in br if (x < mc) == main]
        d = (lambda a, b: (b - a) % mc) if main else (lambda a, b: b - a)
        nob += [s for s in S if not any(0 <= d(s[0], x) <= d(s[0], s[1]) for x in Bm)]
        emp += [s for s in S if s[0] == s[1]]
        for k in range(len(S) - (0 if main else 1)):
            (a0, b0), (a1, b1) = S[k], S[(k + 1) % len(S)]
            if len(S) > 1 and (d(a0, a1) <= d(a0, b0) if main else a1 < b0):
                ov.append(((a0, b0), (a1, b1)))
    if nob:
        bad.append(f'{len(nob)} corner spans without a brake line: {nob[:4]}')
    if emp:
        bad.append(f'{len(emp)} empty spans (start == end): {emp[:4]}')
    if ov:
        bad.append(f'{len(ov)} touching or overlapping lap spans: {ov[:3]}')
    dup = sorted({x for x in br if br.count(x) > 1})
    if dup:
        bad.append(f'{len(dup)} gates with two brake lines: {dup[:6]}')
    short = [s for s in sp if s[0] != s[1] and ((s[1] - s[0]) % mc if s[0] < mc else s[1] - s[0]) < 3]
    report('K74', 'FAIL' if bad else 'PASS', 'in game',
           'corner spans: each with a brake line, none empty or overlapping (F1_25.exe+0x64069e in the AI update)',
           '; '.join(bad) if bad else f'{len(sp)} spans ({len(short)} shorter than 3 gates, as in some stock lines), {len(br)} brake lines')


SPAWN = re.compile(r'(GridSlot|Garage|PitBox|PitStop|PitExit|PitEntry|Spawn|Start)', re.I)   # at the start of the name
NOT_SPAWN = re.compile(r'overcast|light|probe|camera|cutscene|audio|occluder|cam_|_cam|trigger', re.I)


def check_spawns(t):
    parsed = t._cache.get('parsed_tiles')
    if t._cache.get('unread_tiles'):
        return skip('KSR', 'in game', 'spawn points', t._cache['unread_tiles'])
    if not parsed:
        return skip('KSR', 'in game', 'spawn points', 'no collision tiles')
    P = np.concatenate([tl.referenced() for tl in parsed.values()] or [np.zeros((0, 3, 3))])
    lo, hi = P[:, :, [0, 2]].min(1), P[:, :, [0, 2]].max(1)

    def heights(x, z):
        c = np.flatnonzero((lo[:, 0] <= x) & (hi[:, 0] >= x) & (lo[:, 1] <= z) & (hi[:, 1] >= z))
        A, Bv, C = P[c, 0], P[c, 1], P[c, 2]
        den = (Bv[:, 2] - C[:, 2]) * (A[:, 0] - C[:, 0]) + (C[:, 0] - Bv[:, 0]) * (A[:, 2] - C[:, 2])
        ok = np.abs(den) >= 1e-12
        den = np.where(ok, den, 1.0)
        w1 = ((Bv[:, 2] - C[:, 2]) * (x - C[:, 0]) + (C[:, 0] - Bv[:, 0]) * (z - C[:, 2])) / den
        w2 = ((C[:, 2] - A[:, 2]) * (x - C[:, 0]) + (A[:, 0] - C[:, 0]) * (z - C[:, 2])) / den
        w3 = 1 - w1 - w2
        inside = ok & (w1 >= -1e-6) & (w2 >= -1e-6) & (w3 >= -1e-6)
        return (w1 * A[:, 1] + w2 * Bv[:, 1] + w3 * C[:, 1])[inside]
    n, roof, none = 0, [], []
    for _layer, inst in t.layers():
        for nm, (x, y, z), model in inst:
            if model or not SPAWN.match(nm) or NOT_SPAWN.search(nm) or y <= -200:   # models (garage doors) are no markers
                continue
            n += 1
            hs = heights(x, z)
            if not ((hs <= y + 3) & (hs >= y - 5)).any():
                none.append(nm)
            up = hs[(hs > y + 1) & (hs < y + 60)]
            if len(up):
                roof.append(f'{nm} +{up.min() - y:.0f} m')
    if not n:
        return skip('KSR', 'in game', 'spawn points', 'no spawn markers (GridSlot / Garage / PitBox ...) in the WOInstances layers')
    report('KSR', 'FAIL' if roof or none else 'PASS', 'in game', 'collision ground under every spawn point and none above it',
           f'{n} spawn markers; collision above {len(roof)}: {roof[:8]}; no ground below {len(none)}: {none[:8]}')


def check_pit_release(t):
    ts, mk = t.trackspace(), t.markup()
    nm = None
    if ts:
        nm = 'pit_1' if 'pit_1' in ts else next((k for k in ts if k and k.startswith('pit')), None)
    if not nm or not mk:
        return skip('K78', 'in game', 'pit boxes before the pit release', 'no TrackSpace pit spline or no track markup')
    S = ts[nm]
    arc = np.r_[0, np.cumsum(np.linalg.norm(np.diff(S[:, [0, 2]], axis=0), axis=1))]
    L = float(arc[-1])
    boxes = sorted(float(arc[int(np.argmin(np.linalg.norm(S[:, [0, 2]] - p[[0, 2]], axis=1)))])
                   for layer, inst in t.layers() if 'vehicles' in layer and 'myteam' not in layer
                   for nme, p, _m in inst if re.fullmatch(r'PitBox\d+', nme) and p[1] > -100)
    z = {k: float(mk[n][a]) * L for k, (n, a) in {'release': ('pit_control_release', 'Start'), 'limiter_end': ('pit_limiter_on', 'End'),
                                                   'exit': ('pitlane_exit_zone', 'Start')}.items() if n in mk and a in mk[n]}
    if not boxes or not z:
        return skip('K78', 'in game', 'pit boxes before the pit release', f'no PitBox markers or pit markup on {nm}')
    last = boxes[-1]
    bad = []
    if 'release' in z and z['release'] - last < 15:
        bad.append(f'pit_control_release starts {z["release"] - last:+.0f} m from the last PitBox (stock >= +35 m)')
    for k in ('limiter_end', 'exit'):
        if k in z and z[k] - last < -5:
            bad.append(f'{k} {z[k] - last:+.0f} m from the last PitBox (stock >= -2 m)')
    report('K78', 'FAIL' if bad else 'PASS', 'in game', 'every pit box lies before the pit release and exit',
           ('; '.join(bad) + ' - the team of the last boxes is released before its box and retires') if bad else
           f'{len(boxes)} boxes on {nm} ({L:.0f} m): ' + ', '.join(f'{k} {v - last:+.0f} m' for k, v in z.items()))


def run(path, ref_path=None):
    t = Track(path)
    ref = Track(ref_path) if ref_path else None
    for rt in ('TRN~', 'TrackSpace', 'TSQuadTree', 'TS', 'AISplineData', 'TM'):
        if not t.a.of_type(rt):
            report('KR', 'FAIL', 'stock', 'track resources present', f'no {rt} resource')
    check_collision(t, ref)
    check_trackspace(t)
    if check_ai_numbers(t):
        check_ai(t)
        check_tsd(t)
    check_spawns(t)
    check_pit_release(t)
    report('KM', 'FAIL' if t.md5_bad else 'PASS', 'stock', 'resource MD5 matches its data',
           f'MD5 mismatch: {t.md5_bad}' if t.md5_bad else 'all read resources match')
    return RESULTS


def erp_from(path, tmp):
    if not zipfile.is_zipfile(path):
        return path
    with zipfile.ZipFile(path) as z:
        cand = [n for n in z.namelist() if n.lower().endswith('.erp') and (n.startswith('track/') or '/wep/' in n)]
        if not cand:
            sys.exit(f'{path}: no track ERP inside')
        best = max(cand, key=lambda n: z.getinfo(n).file_size)
        return z.extract(best, tmp)


def main():
    ap = argparse.ArgumentParser(description='Check the content of an F1 25 track ERP offline')
    ap.add_argument('track', help='track ERP (wep/<slot>_common.erp or an addon track/*.erp) or a .swoftyaddon')
    ap.add_argument('--ref', help='stock ERP of the slot the track was built on')
    ap.add_argument('--json', action='store_true')
    a = ap.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        res = run(erp_from(a.track, tmp), erp_from(a.ref, tmp) if a.ref else None)
    if a.json:
        print(json.dumps(res, indent=1))
    else:
        for r in res:
            print(f"{r['status']:4} {r['code']:4} [{r['evidence']}] {r['title']}: {r['detail']}")
        n = {s: sum(r['status'] == s for r in res) for s in ('FAIL', 'WARN', 'PASS', 'SKIP')}
        print(' '.join(f'{v} {k}' for k, v in n.items()))
    sys.exit(1 if any(r['status'] == 'FAIL' for r in res) else 0)


if __name__ == '__main__':
    main()
