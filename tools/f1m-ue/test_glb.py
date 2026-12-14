"""glb.py's mesh names and meshes-only copy for the editor import: python -m unittest discover -s tools/f1m-ue."""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glb  # noqa: E402


def doc():
    meshes = [{'name': n, 'primitives': [{'attributes': {'POSITION': 0}, 'material': 0}]}
              for n in ('wall_0.idf:sponsor_1', 'wall_0.idf:sponsor_1_x1:lod1', 'wall_1.idf:sponsor_1', 'road.idf',
                        'loose.idf:kerb_x2:lod2', 'unplaced.idf:bin')]
    nodes = [{'name': 'a', 'mesh': 0, 'translation': [1, 2, 3]}, {'name': 'b', 'mesh': 2}, {'name': 'c', 'mesh': 2},
             {'name': 'd', 'mesh': 3, 'children': [4]}, {'name': 'e', 'mesh': 0}]
    return {'asset': {'version': '2.0'}, 'meshes': meshes, 'nodes': nodes, 'scenes': [{'nodes': [0, 1, 2, 3]}],
            'materials': [{'name': 'asphalt', 'pbrMetallicRoughness': {'baseColorTexture': {'index': 0}}}],
            'textures': [{'source': 0}], 'images': [{'uri': 'textures/a.png'}],
            'accessors': [{'bufferView': 0, 'componentType': 5126, 'count': 1, 'type': 'VEC3'}],
            'bufferViews': [{'buffer': 0, 'byteLength': 12}], 'buffers': [{'byteLength': 12}]}


class NeutralMaterialNames(unittest.TestCase):
    SOURCE = 'eaid://environment_package/tracks/jerez/terrain/materials/stage4/asphalt_track.material'

    def test_no_source_path_survives_and_the_surface_does(self):
        name = glb.neutral_material_name(self.SOURCE)
        self.assertRegex(name, r'^asphalt_[0-9a-f]{8}$')
        self.assertEqual(glb.surface_pm('MI_' + name), 'PM_Asphalt')

    def test_each_surface_class_reads_back_from_its_neutral_name(self):
        for source, pm in (('eaid://x/materials/stage4/kerb.material', 'PM_Kerbs'),
                           ('eaid://x/materials/stage4/gravel.material', 'PM_Gravel'),
                           ('eaid://x/materials/stage4/sand.material', 'PM_Sand'),
                           ('eaid://x/materials/stage4/grass.material', 'PM_Grass'),
                           ('eaid://x/materials/stage4/concrete.material', 'PM_Concrete'),
                           ('eaid://x/materials/stage37/road_marking.material', 'PM_Asphalt')):
            self.assertEqual(glb.surface_pm('MI_' + glb.neutral_material_name(source)), pm)

    def test_a_non_surface_material_is_plain_and_names_differ(self):
        a = glb.neutral_material_name('eaid://x/materials/stage2/billboard.material')
        b = glb.neutral_material_name('eaid://x/materials/stage2/billboard_b.material')
        self.assertTrue(a.startswith('mat_'))
        self.assertNotEqual(a, b)
        self.assertIsNone(glb.surface_pm('MI_' + a))

    def test_the_neutral_name_matches_what_the_old_names_gave(self):
        for source in (self.SOURCE, 'eaid://x/materials/stage2/billboard.material', 'track_lt', 'grid_lt_2'):
            old = glb.surface_pm('MI_' + glb.safe_name(source))
            self.assertEqual(glb.surface_pm('MI_' + glb.neutral_material_name(source)), old, source)


class MeshNames(unittest.TestCase):
    def test_unplaced_lods_are_left_out_and_every_name_is_neutral(self):
        names = glb.mesh_names(doc())
        self.assertNotIn(1, names)
        self.assertNotIn(4, names)
        self.assertRegex(names[0], r'^SM_sign_[0-9a-f]{8}$')
        self.assertRegex(names[3], r'^SM_ground_[0-9a-f]{8}$')
        self.assertRegex(names[5], r'^SM_prop_[0-9a-f]{8}$')
        self.assertEqual(len(set(names.values())), len(names))
        self.assertNotIn('sponsor', ' '.join(names.values()))

    def test_meshes_with_one_source_name_are_numbered_most_placed_first(self):
        d = doc()
        d['meshes'][2]['name'] = d['meshes'][0]['name']
        names = glb.mesh_names(d)
        self.assertEqual(names[2], names[0] + '_2')

    def test_texture_names_are_neutral(self):
        self.assertRegex(glb.neutral_texture_name('core_track_tint_a_01_dh.tif'), r'^T_ground_[0-9a-f]{8}$')
        self.assertRegex(glb.neutral_texture_name('jer_banner_03.png'), r'^T_sign_[0-9a-f]{8}$')

    def test_a_cut_name_never_ends_in_an_underscore(self):
        self.assertEqual(glb.short_name('wall.idf:' + 'a' * 55 + '_b'), 'a' * 55)
        self.assertEqual(glb.short_name('x.idf:___'), 'Unnamed')

    def test_placed_meshes_are_those_on_scene_nodes(self):
        self.assertEqual(glb.placed_meshes(doc()), [0, 2, 3])


class MeshesOnly(unittest.TestCase):
    def test_each_mesh_once_under_its_own_name_with_no_transform_or_textures(self):
        d = doc()
        names = {i: n for i, n in glb.mesh_names(d).items() if i in set(glb.placed_meshes(d))}
        out = glb.meshes_only(d, names)
        self.assertEqual([n['name'] for n in out['nodes']], [names[0], names[2], names[3]])
        self.assertEqual([m['name'] for m in out['meshes']], [names[0], names[2], names[3]])
        self.assertTrue(all(set(n) == {'name', 'mesh'} for n in out['nodes']))
        self.assertEqual(out['materials'], [{'name': 'asphalt'}])
        self.assertNotIn('images', out)
        with tempfile.TemporaryDirectory() as t:
            path = os.path.join(t, 'm.glb')
            glb.write(path, out, b'\0' * 12)
            back, binary = glb.read(path)
        self.assertEqual(back['nodes'], out['nodes'])
        self.assertEqual(len(binary), 12)


if __name__ == '__main__':
    unittest.main()
