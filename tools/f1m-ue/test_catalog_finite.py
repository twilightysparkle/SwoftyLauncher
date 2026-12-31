import unittest

import catalog


class Regression(unittest.TestCase):
    def test_catalog_finite(self):
        import json
        item = catalog.describe('StaticMesh', {'ApproxSize': '10xNaNx3', 'Triangles': '120'})
        self.assertEqual(item, {'class': 'StaticMesh', 'triangles': 120})
        json.dumps(item, allow_nan=False)
