"""Binary glTF 2.0 (.glb) reading and writing for the track cook, standard library only.

glTF is right-handed, Y up, in metres. The pipeline's fixed mapping to Unreal (left-handed, Z up, centimetres) is
`K`: UE.x = 100 * gltf.z, UE.y = -100 * gltf.x, UE.z = 100 * gltf.y. port-export writes track.glb and racing.json in
glTF space; the editor import measures how the engine's glTF importer maps axes and corrects to `K`, so a point means
the same place in the cooked level, the race line and the substitutions.
"""

import collections
import copy
import hashlib
import json
import math
import re
import struct
import zlib

K = ((0.0, 0.0, 100.0), (-100.0, 0.0, 0.0), (0.0, 100.0, 0.0))
GLB_MAGIC = 0x46546C67
JSON_CHUNK = 0x4E4F534A
BIN_CHUNK = 0x004E4942
COMPONENTS = {5120: ('b', 1), 5121: ('B', 1), 5122: ('h', 2), 5123: ('H', 2), 5125: ('I', 4), 5126: ('f', 4)}
WIDTH = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4, 'MAT2': 4, 'MAT3': 9, 'MAT4': 16}
LOD_MESH = re.compile(r'^(.*)_x(\d+):lod(\d+)$')


SURFACES = [
    (r'kerb|curb|rumble', 'PM_Kerbs', 'kerb'),
    (r'gravel', 'PM_Gravel', 'gravel'),
    (r'sand', 'PM_Sand', 'sand'),
    (r'grass|turf', 'PM_Grass', 'grass'),
    (r'concrete', 'PM_Concrete', 'concrete'),
    (r'asphalt|tarmac|road|marking|pit_?lane|track_?surface|(^|_)(track|grid|line)_lt(_|$)|decal_line', 'PM_Asphalt',
     'asphalt'),
]


def safe_name(name):
    out = ''.join(c if c.isalnum() or c == '_' else '_' for c in name)
    return out.strip('_') or 'Unnamed'


def material_leaf(asset_name):
    low = asset_name.lower()
    if 'materials_' in low:
        low = low.rsplit('materials_', 1)[1]
    return re.sub(r'^stage\d+_', '', low)


def surface_pm(asset_name):
    leaf = material_leaf(asset_name)
    return next((pm for pattern, pm, _ in SURFACES if re.search(pattern, leaf)), None)


def neutral_material_name(source_name):
    """The asset and slot name of a glTF material in the cooked set: its surface class (the words surfaces.py reads) or
    `mat`, and eight hex digits of a hash of the source name, so no path of the source game reaches a container."""
    pm = surface_pm('MI_' + safe_name(source_name))
    word = next((w for _, p, w in SURFACES if p == pm), 'mat')
    return f'{word}_{source_hash(source_name)}'


PARTS = [
    (r'wall|barrier|armco|fenc|guard|tecpro|bollard|rail|catch', 'barrier'),
    (r'stand|tribune|seat|arena|crowd', 'stand'),
    (r'tree|bush|palm|hedge|shrub|plant|vegetation|foliage', 'plant'),
    (r'build|house|hall|garage|tower|bridge|gantry|pit|paddock|hotel|office|roof', 'building'),
    (r'sign|board|banner|advert|logo|sponsor|flag|billboard|hoarding', 'sign'),
    (r'kerb|curb|rumble', 'kerb'),
    (r'light|lamp|pole|mast|camera|speaker', 'pole'),
    (r'terrain|ground|road|asphalt|tarmac|track|grass|sand|gravel|concrete', 'ground'),
]


def part_word(source_name):
    low = source_name.split(':')[-1].lower()
    return next((word for pattern, word in PARTS if re.search(pattern, low)), 'prop')


def source_hash(source_name):
    return hashlib.sha1(source_name.encode()).hexdigest()[:8]


def neutral_mesh_name(source_name):
    """A placed mesh's asset name in the cooked set: SM_<part>_<hash8>, the part a generic word for what the source
    name suggests, the hash that of the full source name; nothing of the source game's own names reaches a container."""
    return f'SM_{part_word(source_name)}_{source_hash(source_name)}'


def neutral_texture_name(source_name):
    """A texture asset's name: T_<surface or part>_<hash8> (the use suffix is the importer's)."""
    pm = surface_pm('MI_' + safe_name(source_name))
    word = next((w for _, p, w in SURFACES if p == pm), None) or part_word(source_name)
    return f'T_{word}_{source_hash(source_name)}'


def to_ue(p):
    return tuple(sum(K[r][c] * p[c] for c in range(3)) for r in range(3))


def from_ue(p):
    return (-p[1] / 100.0, p[2] / 100.0, p[0] / 100.0)


def read(path):
    with open(path, 'rb') as f:
        data = f.read()
    if len(data) < 12:
        raise ValueError(f'{path}: truncated GLB header')
    magic, version, length = struct.unpack_from('<III', data, 0)
    if magic != GLB_MAGIC or version != 2:
        raise ValueError(f'{path}: not a glTF 2.0 binary')
    if length != len(data):
        raise ValueError(f'{path}: GLB length differs from file size')
    i = 12
    doc, binary = None, b''
    while i < length:
        if length - i < 8:
            raise ValueError(f'{path}: truncated GLB chunk header')
        size, kind = struct.unpack_from('<II', data, i)
        if size > length - i - 8:
            raise ValueError(f'{path}: truncated GLB chunk')
        chunk = data[i + 8:i + 8 + size]
        if kind == JSON_CHUNK:
            doc = json.loads(chunk.decode('utf-8'))
        elif kind == BIN_CHUNK:
            binary = chunk
        i += 8 + size
    if doc is None:
        raise ValueError(f'{path}: no JSON chunk')
    return doc, binary


def write(path, doc, binary=b''):
    body = json.dumps(doc, separators=(',', ':')).encode('utf-8')
    body += b' ' * (-len(body) % 4)
    binary = binary + b'\0' * (-len(binary) % 4)
    total = 12 + 8 + len(body) + (8 + len(binary) if binary else 0)
    with open(path, 'wb') as f:
        f.write(struct.pack('<III', GLB_MAGIC, 2, total))
        f.write(struct.pack('<II', len(body), JSON_CHUNK))
        f.write(body)
        if binary:
            f.write(struct.pack('<II', len(binary), BIN_CHUNK))
            f.write(binary)


def short_name(name, cap=56):
    base = re.sub(r'\.idf$', '', name.split(':')[-1])
    out = ''.join(c if c.isalnum() or c == '_' else '_' for c in base).strip('_') or 'Unnamed'
    return out[:cap].rstrip('_') or 'Unnamed'


def mesh_names(doc):
    """A short unique asset name for every mesh but a creator's unplaced LODs (<mesh>_xN:lodN, on no node): the
    model's own name after the last ':', most placed first, a clash numbered _2, _3..."""
    uses = collections.Counter(n['mesh'] for n in doc.get('nodes', []) if 'mesh' in n)
    names = [m.get('name') or f'Mesh{i}' for i, m in enumerate(doc.get('meshes', []))]
    keep = [i for i, n in enumerate(names) if not (LOD_MESH.match(n) and not uses.get(i))]
    taken, out = set(), {}
    for i in sorted(keep, key=lambda i: (-uses.get(i, 0), i)):
        s = neutral_mesh_name(names[i])
        name, k = s, 1
        while name.lower() in taken:
            k += 1
            name = f'{s}_{k}'
        taken.add(name.lower())
        out[i] = name
    return out


def placed_meshes(doc):
    return sorted({doc['nodes'][n]['mesh'] for n, _ in world_nodes(doc) if 'mesh' in doc['nodes'][n]})


def meshes_only(doc, names):
    """doc's meshes in `names` ({mesh index: name}), each once under a root node of that name with no transform, and
    its materials by name alone (no textures): what the engine's importer turns into one asset per mesh, named as
    asked and in the mesh's own space."""
    out = {k: doc[k] for k in ('asset', 'buffers', 'bufferViews', 'accessors') if k in doc}
    out['materials'] = [dict(name=m.get('name') or f'Material{k}', **({'doubleSided': True} if m.get('doubleSided')
                                                                       else {}))
                        for k, m in enumerate(doc.get('materials', []))]
    out['meshes'], out['nodes'] = [], []
    for i, name in sorted(names.items()):
        mesh = copy.deepcopy(doc['meshes'][i])
        mesh['name'] = name
        out['nodes'].append({'name': name, 'mesh': len(out['meshes'])})
        out['meshes'].append(mesh)
    out['scenes'] = [{'nodes': list(range(len(out['nodes'])))}]
    out['scene'] = 0
    return out


def buffer_view(doc, binary, index):
    v = doc['bufferViews'][index]
    start = v.get('byteOffset', 0)
    return binary[start:start + v['byteLength']], v.get('byteStride')


def accessor(doc, binary, index):
    a = doc['accessors'][index]
    fmt, size = COMPONENTS[a['componentType']]
    width = WIDTH[a['type']]
    one = struct.Struct('<' + fmt * width)
    if 'bufferView' in a:
        view, stride = buffer_view(doc, binary, a['bufferView'])
        stride = stride or size * width
        base = a.get('byteOffset', 0)
        out = [one.unpack_from(view, base + k * stride) for k in range(a['count'])]
    else:
        out = [(0,) * width] * a['count']
    if 'sparse' in a:
        sparse = a['sparse']
        indices, values = sparse['indices'], sparse['values']
        if indices['componentType'] not in (5121, 5123, 5125):
            raise ValueError('invalid sparse index type')
        index_format = struct.Struct('<' + COMPONENTS[indices['componentType']][0])
        ids, _ = buffer_view(doc, binary, indices['bufferView'])
        data, _ = buffer_view(doc, binary, values['bufferView'])
        previous = -1
        for k in range(sparse['count']):
            i, = index_format.unpack_from(ids, indices.get('byteOffset', 0) + k * index_format.size)
            if not previous < i < len(out):
                raise ValueError('invalid sparse index')
            out[i] = one.unpack_from(data, values.get('byteOffset', 0) + k * one.size)
            previous = i
    return out


def image_bytes(doc, binary, index):
    img = doc['images'][index]
    if 'bufferView' in img:
        return buffer_view(doc, binary, img['bufferView'])[0], img.get('mimeType', 'image/png')
    return None, img.get('uri')


def node_matrix(node):
    if 'matrix' in node:
        m = node['matrix']
        return [[m[c * 4 + r] for c in range(4)] for r in range(4)]
    t = node.get('translation', [0, 0, 0])
    x, y, z, w = node.get('rotation', [0, 0, 0, 1])
    s = node.get('scale', [1, 1, 1])
    r = [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
         [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
         [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]
    return [[r[i][0] * s[0], r[i][1] * s[1], r[i][2] * s[2], t[i]] for i in range(3)] + [[0, 0, 0, 1]]


def matmul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]


def world_nodes(doc):
    """(node index, world matrix) for every node of the default scene, parents first."""
    scene = doc.get('scenes', [{}])[doc.get('scene', 0)] if doc.get('scenes') else {'nodes': []}
    out = []
    stack = [(n, [[1 if i == j else 0 for j in range(4)] for i in range(4)]) for n in scene.get('nodes', [])]
    seen = set()
    while stack:
        n, parent = stack.pop()
        if n in seen or not 0 <= n < len(doc['nodes']):
            raise ValueError(f'invalid or repeated scene node {n}')
        seen.add(n)
        world = matmul(parent, node_matrix(doc['nodes'][n]))
        out.append((n, world))
        stack.extend((c, world) for c in doc['nodes'][n].get('children', []))
    return out


def png(width, height, pixels, channels=3):
    """PNG bytes for 8-bit RGB(A) `pixels`: a bytes-like of width * height * channels, rows top first."""
    kind = {3: 2, 4: 6, 1: 0}[channels]
    row = width * channels
    raw = b''.join(b'\0' + bytes(pixels[y * row:(y + 1) * row]) for y in range(height))

    def chunk(tag, body):
        return struct.pack('>I', len(body)) + tag + body + struct.pack('>I', zlib.crc32(tag + body) & 0xFFFFFFFF)

    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, kind, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b''))


class Writer:
    def __init__(self, generator='swofty f1m-ue'):
        self.doc = {'asset': {'version': '2.0', 'generator': generator}, 'scene': 0, 'scenes': [{'nodes': []}],
                    'nodes': [], 'meshes': [], 'materials': [], 'textures': [], 'images': [], 'samplers': [],
                    'accessors': [], 'bufferViews': [], 'buffers': []}
        self.bin = bytearray()

    def _view(self, data, target=None):
        while len(self.bin) % 4:
            self.bin.append(0)
        v = {'buffer': 0, 'byteOffset': len(self.bin), 'byteLength': len(data)}
        if target:
            v['target'] = target
        self.bin += data
        self.doc['bufferViews'].append(v)
        return len(self.doc['bufferViews']) - 1

    def _accessor(self, values, kind, comp, target=None, bounds=False):
        fmt, _ = COMPONENTS[comp]
        width = WIDTH[kind]
        flat = [c for v in values for c in (v if width > 1 else (v,))]
        a = {'bufferView': self._view(struct.pack('<%d%s' % (len(flat), fmt), *flat), target),
             'componentType': comp, 'count': len(values), 'type': kind}
        if bounds:
            a['min'] = [min(v[i] for v in values) for i in range(width)]
            a['max'] = [max(v[i] for v in values) for i in range(width)]
        self.doc['accessors'].append(a)
        return len(self.doc['accessors']) - 1

    def texture(self, name, png_bytes, repeat=True):
        wrap = 10497 if repeat else 33071  # REPEAT or CLAMP_TO_EDGE
        sampler = {'magFilter': 9729, 'minFilter': 9987, 'wrapS': wrap, 'wrapT': wrap}
        samplers = self.doc['samplers']
        if sampler not in samplers:
            samplers.append(sampler)
        self.doc['images'].append({'name': name, 'mimeType': 'image/png', 'bufferView': self._view(png_bytes)})
        self.doc['textures'].append({'name': name, 'sampler': samplers.index(sampler), 'source': len(self.doc['images']) - 1})
        return len(self.doc['textures']) - 1

    def material(self, name, base_color_texture=None, base_color=(1, 1, 1, 1), metallic=0.0, roughness=0.8,
                 normal_texture=None, double_sided=False):
        pbr = {'baseColorFactor': list(base_color), 'metallicFactor': metallic, 'roughnessFactor': roughness}
        if base_color_texture is not None:
            pbr['baseColorTexture'] = {'index': base_color_texture}
        m = {'name': name, 'pbrMetallicRoughness': pbr, 'doubleSided': double_sided}
        if normal_texture is not None:
            m['normalTexture'] = {'index': normal_texture}
        self.doc['materials'].append(m)
        return len(self.doc['materials']) - 1

    def mesh(self, name, primitives):
        """primitives: dicts with positions, normals, uvs (lists of tuples), indices (flat list), material."""
        prims = []
        for p in primitives:
            attrs = {'POSITION': self._accessor(p['positions'], 'VEC3', 5126, 34962, bounds=True)}
            if p.get('normals'):
                attrs['NORMAL'] = self._accessor(p['normals'], 'VEC3', 5126, 34962)
            if p.get('uvs'):
                attrs['TEXCOORD_0'] = self._accessor(p['uvs'], 'VEC2', 5126, 34962)
            comp = 5125 if len(p['positions']) > 65535 else 5123
            prim = {'attributes': attrs, 'indices': self._accessor(p['indices'], 'SCALAR', comp, 34963), 'mode': 4}
            if p.get('material') is not None:
                prim['material'] = p['material']
            prims.append(prim)
        self.doc['meshes'].append({'name': name, 'primitives': prims})
        return len(self.doc['meshes']) - 1

    def node(self, name, mesh=None, translation=None, rotation=None, scale=None, root=True):
        n = {'name': name}
        if mesh is not None:
            n['mesh'] = mesh
        for key, v in (('translation', translation), ('rotation', rotation), ('scale', scale)):
            if v is not None:
                n[key] = list(v)
        self.doc['nodes'].append(n)
        index = len(self.doc['nodes']) - 1
        if root:
            self.doc['scenes'][0]['nodes'].append(index)
        return index

    def write(self, path):
        doc = {k: v for k, v in self.doc.items() if v != []}
        while len(self.bin) % 4:
            self.bin.append(0)
        doc['buffers'] = [{'byteLength': len(self.bin)}]
        j = json.dumps(doc, separators=(',', ':')).encode('utf-8')
        j += b' ' * ((-len(j)) % 4)
        total = 12 + 8 + len(j) + 8 + len(self.bin)
        with open(path, 'wb') as f:
            f.write(struct.pack('<III', GLB_MAGIC, 2, total))
            f.write(struct.pack('<II', len(j), JSON_CHUNK) + j)
            f.write(struct.pack('<II', len(self.bin), BIN_CHUNK) + bytes(self.bin))


def calibration(path):
    """A one-node glb whose box spans x 1..2, y 3..7, z -12..-10 m: distinct extents and off-origin centres, so the
    imported mesh's bounds show which axis and sign of the engine each glTF axis became, and the scale."""
    w = Writer()
    lo, hi = (1.0, 3.0, -12.0), (2.0, 7.0, -10.0)
    corners = [(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
    faces = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
    idx = [i for a, b, c, d in faces for i in (a, b, c, a, c, d)]
    mat = w.material('M_Calibration')
    w.node('Calibration', w.mesh('Calibration', [{'positions': corners, 'indices': idx, 'material': mat}]))
    w.write(path)
    return lo, hi


def solve_axes(lo, hi, ue_min, ue_max):
    """The 3x3 matrix M with UE = M * gltf from the calibration box and the bounds the importer gave it."""
    m = [[0.0] * 3 for _ in range(3)]
    g_ext = [hi[i] - lo[i] for i in range(3)]
    g_mid = [(hi[i] + lo[i]) / 2 for i in range(3)]
    u_ext = [ue_max[i] - ue_min[i] for i in range(3)]
    u_mid = [(ue_max[i] + ue_min[i]) / 2 for i in range(3)]
    used = set()
    for gi in range(3):
        best = None
        for ui in range(3):
            if ui in used or u_ext[ui] <= 0:
                continue
            scale = u_ext[ui] / g_ext[gi]
            others = [u_ext[uj] / g_ext[gj] for gj, uj in zip([g for g in range(3) if g != gi],
                                                              [u for u in range(3) if u != ui])]
            err = sum(abs(o - scale) for o in others)
            if best is None or err < best[0]:
                best = (err, ui, scale)
        _, ui, scale = best
        used.add(ui)
        sign = 1.0 if (u_mid[ui] >= 0) == (g_mid[gi] >= 0) else -1.0
        m[ui][gi] = sign * scale
    return m


def correction(m):
    """The rotation (and scale) that takes the importer's placement M * g to the pipeline's K * g: K * M^-1."""
    inv = [[0.0] * 3 for _ in range(3)]
    for r in range(3):
        for c in range(3):
            if m[r][c]:
                inv[c][r] = 1.0 / m[r][c]
    return [[sum(K[r][k] * inv[k][c] for k in range(3)) for c in range(3)] for r in range(3)]


def quaternion(r):
    """(x, y, z, w) of the rotation matrix r (column vectors, orthonormal)."""
    t = r[0][0] + r[1][1] + r[2][2]
    if t > 0:
        s = math.sqrt(t + 1.0) * 2
        return ((r[2][1] - r[1][2]) / s, (r[0][2] - r[2][0]) / s, (r[1][0] - r[0][1]) / s, 0.25 * s)
    if r[0][0] > r[1][1] and r[0][0] > r[2][2]:
        s = math.sqrt(1.0 + r[0][0] - r[1][1] - r[2][2]) * 2
        return (0.25 * s, (r[0][1] + r[1][0]) / s, (r[0][2] + r[2][0]) / s, (r[2][1] - r[1][2]) / s)
    if r[1][1] > r[2][2]:
        s = math.sqrt(1.0 + r[1][1] - r[0][0] - r[2][2]) * 2
        return ((r[0][1] + r[1][0]) / s, 0.25 * s, (r[1][2] + r[2][1]) / s, (r[0][2] - r[2][0]) / s)
    s = math.sqrt(1.0 + r[2][2] - r[0][0] - r[1][1]) * 2
    return ((r[0][2] + r[2][0]) / s, (r[1][2] + r[2][1]) / s, 0.25 * s, (r[1][0] - r[0][1]) / s)


def decompose(m4):
    """(translation, (x, y, z, w) rotation, scale) of a 4x4 affine matrix (column vectors) with no shear."""
    cols = [[m4[r][c] for r in range(3)] for c in range(3)]
    scale = [math.sqrt(sum(v * v for v in col)) for col in cols]
    det = (cols[0][0] * (cols[1][1] * cols[2][2] - cols[2][1] * cols[1][2])
           - cols[1][0] * (cols[0][1] * cols[2][2] - cols[2][1] * cols[0][2])
           + cols[2][0] * (cols[0][1] * cols[1][2] - cols[1][1] * cols[0][2]))
    if det < 0:
        scale[0] = -scale[0]
    r = [[cols[c][rr] / scale[c] if scale[c] else 0.0 for c in range(3)] for rr in range(3)]
    return (m4[0][3], m4[1][3], m4[2][3]), quaternion(r), tuple(scale)


def gltf_to_ue_matrix(m4):
    """A glTF-space placement matrix (metres, glTF axes) expressed in UE space (centimetres, UE axes): K P K^-1."""
    k4 = [list(K[0]) + [0], list(K[1]) + [0], list(K[2]) + [0], [0, 0, 0, 1]]
    kinv = [[0.0] * 4 for _ in range(4)]
    for r in range(3):
        for c in range(3):
            if K[r][c]:
                kinv[c][r] = 1.0 / K[r][c]
    kinv[3][3] = 1.0
    return matmul(matmul(k4, m4), kinv)
