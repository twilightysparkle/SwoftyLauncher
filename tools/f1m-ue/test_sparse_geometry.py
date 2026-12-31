import unittest

import glb


class Regression(unittest.TestCase):
    def test_sparse_geometry(self):
        import struct
        doc = {'bufferViews': [{'byteLength': 1}, {'byteOffset': 4, 'byteLength': 12}],
               'accessors': [{'type': 'VEC3', 'count': 2, 'componentType': 5126,
                              'sparse': {'count': 1, 'indices': {'bufferView': 0, 'componentType': 5121},
                                         'values': {'bufferView': 1}}}]}
        data = struct.pack('<B3x3f', 1, 2, 3, 4)
        self.assertEqual(glb.accessor(doc, data, 0), [(0, 0, 0), (2, 3, 4)])
        with self.assertRaises(ValueError):
            glb.accessor(doc, bytes([2]) + data[1:], 0)
