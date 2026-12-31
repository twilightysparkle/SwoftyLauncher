import unittest

import glb


class Regression(unittest.TestCase):
    def test_scene_graph(self):
        doc = {'nodes': [{'children': [1]}, {}], 'scenes': [{'nodes': [0]}]}
        self.assertEqual([i for i, _ in glb.world_nodes(doc)], [0, 1])
        for children in ([1, 1], [-1], [0]):
            doc['nodes'][0]['children'] = children
            with self.assertRaises(ValueError):
                glb.world_nodes(doc)
