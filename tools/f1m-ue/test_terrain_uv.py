"""terrain_uv.py on a small glb: python -m unittest discover -s tools/f1m-ue."""

import os
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import terrain_uv  # noqa: E402

POINTS = [(0.0, 0.0, 0.0), (12.0, 0.0, 0.0), (0.0, 0.0, 24.0)]


def track():
    binary = b''.join(struct.pack('<3f', *p) for p in POINTS) + struct.pack('<6f', 0, 0, 1, 0, 0, 1)
    prim = lambda mat: {'attributes': {'POSITION': 0, 'TEXCOORD_0': 1}, 'material': mat}
    doc = {
        'asset': {'version': '2.0'},
        'meshes': [{'primitives': [prim(0), prim(1), prim(2)]}],
        'materials': [
            {'name': 'eaid://x/stage4/grass.material', 'extras': {'shader': 'terrain_single'}},
            {'name': 'eaid://x/stage4/road_marking.material', 'extras': {'shader': 'terrain_single'}},
            {'name': 'eaid://x/stage4/paint.material', 'extras': {'shader': 'track_local'}},
        ],
        'accessors': [{'bufferView': 0, 'componentType': 5126, 'count': 3, 'type': 'VEC3'},
                      {'bufferView': 1, 'componentType': 5126, 'count': 3, 'type': 'VEC2'}],
        'bufferViews': [{'buffer': 0, 'byteLength': 36}, {'buffer': 0, 'byteOffset': 36, 'byteLength': 24}],
        'buffers': [{'byteLength': len(binary)}],
    }
    return doc, binary


class TerrainUv(unittest.TestCase):
    def test_terrain_primitives_get_metre_uvs_and_markings_and_other_shaders_keep_theirs(self):
        doc, binary = track()
        with tempfile.TemporaryDirectory() as d:
            src, dst = os.path.join(d, 'a.glb'), os.path.join(d, 'b.glb')
            terrain_uv.write_glb(src, doc, binary)
            stats, added = terrain_uv.run(src, dst)
            out, blob = terrain_uv.read_glb(dst)
        self.assertEqual(stats, {'grass.material': 1})
        self.assertEqual(added, 1)
        prims = out['meshes'][0]['primitives']
        self.assertEqual(prims[1]['attributes']['TEXCOORD_0'], 1)
        self.assertEqual(prims[2]['attributes']['TEXCOORD_0'], 1)
        acc = out['accessors'][prims[0]['attributes']['TEXCOORD_0']]
        view = out['bufferViews'][acc['bufferView']]
        uv = [struct.unpack_from('<2f', blob, view['byteOffset'] + 8 * i) for i in range(acc['count'])]
        tile = terrain_uv.tile_of('grass.material')
        self.assertEqual(uv, [(p[0] / tile, p[2] / tile) for p in POINTS])


if __name__ == '__main__':
    unittest.main()
