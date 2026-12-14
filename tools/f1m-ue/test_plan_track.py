"""plan_track.py on a small track.glb: python -m unittest discover -s tools/f1m-ue."""

import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glb  # noqa: E402
import plan_track  # noqa: E402

SOURCE = 'eaid://environment_package/tracks/x/terrain/materials/stage4/kerb.material'


def track():
    prim = {'attributes': {'POSITION': 0}, 'indices': 1, 'material': 0}
    meshes = [{'name': n, 'primitives': [dict(prim)]}
              for n in ('wall_0.idf:wall_a', 'wall_0.idf:wall_a_x1:lod1', 'wall_0.idf:wall_a_x2:lod2')]
    nodes = [{'name': 'a', 'mesh': 0}, {'name': 'b', 'mesh': 0}]
    return {'asset': {'version': '2.0'}, 'meshes': meshes, 'nodes': nodes, 'scenes': [{'nodes': [0, 1]}],
            'materials': [{'name': SOURCE}], 'textures': [], 'images': [],
            'accessors': [{'bufferView': 0, 'componentType': 5126, 'count': 3, 'type': 'VEC3'},
                          {'bufferView': 1, 'componentType': 5123, 'count': 3, 'type': 'SCALAR'}],
            'bufferViews': [{'buffer': 0, 'byteLength': 36}, {'buffer': 0, 'byteOffset': 36, 'byteLength': 6}],
            'buffers': [{'byteLength': 44}]}


class Plan(unittest.TestCase):
    def test_the_lods_glb_carries_the_neutral_material_names_and_the_chain(self):
        with tempfile.TemporaryDirectory() as src, tempfile.TemporaryDirectory() as out:
            glb.write(os.path.join(src, 'track.glb'), track(), bytes(44))
            with open(os.path.join(src, 'manifest.json'), 'w') as f:
                json.dump({}, f)
            plan_track.main([src, out, '--name', 'Test'])
            doc, _ = glb.read(os.path.join(out, 'lods.glb'))
            plan = json.load(open(os.path.join(out, 'plan.json')))
        self.assertEqual([m['name'] for m in doc['materials']], ['MI_' + glb.neutral_material_name(SOURCE)])
        self.assertNotIn('eaid', json.dumps(doc['materials']))
        base = glb.neutral_mesh_name('wall_0.idf:wall_a')
        self.assertEqual([m['name'] for m in doc['meshes']], [base + '_LOD1', base + '_LOD2'])
        self.assertEqual([r['lod'] for r in plan['lods'][base]], [1, 2])


if __name__ == '__main__':
    unittest.main()
