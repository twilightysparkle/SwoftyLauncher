"""terrain_uv.py <track.glb> <out.glb> [--report <json>]: gives a port's terrain surfaces tiling texture coordinates.

port-export keeps F1 25's terrain meshes as they are: TEXCOORD_0 is the stored uv of the terrain patch (a quarter of
one unit across a 300 m patch), which F1 25's terrain shaders scale themselves. The glTF masters read UV 0 as it is,
so a tiling grass, gravel or asphalt texture of the game's is stretched over hundreds of metres and renders as a flat
blur. The terrain materials (extras.shader terrain_single or ts_off_ribbon, but not markings, grids or decals, whose uv is their drawing) get a TEXCOORD_0 of their own here:
the primitive's top view, glTF x and z in metres over the tile size of the surface (by material name below). The
primitive's other attributes, the mesh and every other material stay as they are, so the vertex buffers other
surfaces share keep their stored uv.
"""

import argparse
import json
import os
import re
import struct
import sys

SHADERS = ('terrain_single', 'ts_off_ribbon')
TILES = [
    (r'kerb|rumble', 3.0),
    (r'gravel|sand', 4.0),
    (r'grass', 6.0),
    (r'asphalt|road|track|concrete', 5.0),
]
DEFAULT_TILE = 6.0
KEEP = re.compile(r'marking|grid|decal|line|skid|stripe', re.I)
JSON_CHUNK = 0x4E4F534A
BIN_CHUNK = 0x004E4942


def tile_of(name):
    low = name.lower()
    for pattern, size in TILES:
        if re.search(pattern, low):
            return size
    return DEFAULT_TILE


def read_glb(path):
    with open(path, 'rb') as f:
        magic, version, _ = struct.unpack('<4sII', f.read(12))
        if magic != b'glTF' or version != 2:
            raise SystemExit(f'{path} is not a glTF 2 binary')
        length, kind = struct.unpack('<II', f.read(8))
        if kind != JSON_CHUNK:
            raise SystemExit('first chunk is not JSON')
        doc = json.loads(f.read(length))
        length, kind = struct.unpack('<II', f.read(8))
        if kind != BIN_CHUNK:
            raise SystemExit('second chunk is not BIN')
        return doc, f.read(length)


def write_glb(path, doc, binary):
    text = json.dumps(doc, separators=(',', ':')).encode()
    text += b' ' * (-len(text) % 4)
    binary += b'\0' * (-len(binary) % 4)
    with open(path, 'wb') as f:
        total = 12 + 8 + len(text) + 8 + len(binary)
        f.write(struct.pack('<4sII', b'glTF', 2, total))
        f.write(struct.pack('<II', len(text), JSON_CHUNK) + text)
        f.write(struct.pack('<II', len(binary), BIN_CHUNK) + binary)


def positions(doc, binary, index):
    acc = doc['accessors'][index]
    view = doc['bufferViews'][acc['bufferView']]
    stride = view.get('byteStride') or 12
    start = view.get('byteOffset', 0) + acc.get('byteOffset', 0)
    return [struct.unpack_from('<3f', binary, start + i * stride) for i in range(acc['count'])]


def run(src, dst, report=None):
    doc, binary = read_glb(src)
    binary = bytearray(binary)
    done = {}
    stats = {}
    for mesh in doc['meshes']:
        for prim in mesh['primitives']:
            mat = prim.get('material')
            if mat is None:
                continue
            m = doc['materials'][mat]
            if (m.get('extras') or {}).get('shader') not in SHADERS:
                continue
            if KEEP.search(m.get('name', '')):
                continue
            attrs = prim['attributes']
            pos = attrs['POSITION']
            key = (pos, tile_of(m.get('name', '')))
            if key not in done:
                tile = key[1]
                pts = positions(doc, bytes(binary), pos)
                data = b''.join(struct.pack('<2f', p[0] / tile, p[2] / tile) for p in pts)
                binary += b'\0' * (-len(binary) % 4)
                doc['bufferViews'].append({'buffer': 0, 'byteOffset': len(binary), 'byteLength': len(data)})
                binary += data
                doc['accessors'].append({'bufferView': len(doc['bufferViews']) - 1, 'componentType': 5126,
                                         'count': len(pts), 'type': 'VEC2'})
                done[key] = len(doc['accessors']) - 1
            attrs['TEXCOORD_0'] = done[key]
            name = re.sub(r'^.*/', '', m.get('name', ''))
            stats[name] = stats.get(name, 0) + 1
    doc['buffers'][0]['byteLength'] = len(binary)
    write_glb(dst, doc, bytes(binary))
    if report:
        with open(report, 'w') as f:
            json.dump({'primitives': stats, 'accessors_added': len(done)}, f, indent=1)
    return stats, len(done)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('src')
    ap.add_argument('dst')
    ap.add_argument('--report')
    a = ap.parse_args()
    stats, added = run(a.src, a.dst, a.report)
    print(f'terrain_uv: {sum(stats.values())} primitives, {added} uv sets added')
    for k, v in sorted(stats.items()):
        print(f'  {v:4d} {k}')


if __name__ == '__main__':
    main()
