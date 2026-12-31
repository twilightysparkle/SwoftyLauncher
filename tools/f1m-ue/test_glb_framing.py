import unittest

import glb


class Regression(unittest.TestCase):
    def test_glb_framing(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as d:
            path = Path(d) / 'test.glb'
            glb.write(path, {'asset': {'version': '2.0'}}, b'ABCD')
            self.assertEqual(glb.read(path)[1], b'ABCD')
            path.write_bytes(path.read_bytes()[:-1])
            with self.assertRaises(ValueError):
                glb.read(path)
