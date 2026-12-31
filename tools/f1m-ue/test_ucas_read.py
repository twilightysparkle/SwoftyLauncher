import unittest

import iostore


class Regression(unittest.TestCase):
    def test_ucas_read(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        c = iostore.Container.__new__(iostore.Container)
        c.offsets, c.block_size = [(1, 3), (4, 0)], 4
        c.blocks = [(0, 4, 4, 0)]
        with TemporaryDirectory() as d:
            c.ucas = Path(d) / 'a.ucas'
            c.ucas.write_bytes(b'abc')
            with self.assertRaises(ValueError):
                c.read(0)
            self.assertEqual(c.read(1), b'')
