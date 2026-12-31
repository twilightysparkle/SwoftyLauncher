import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import pack_addon


class PackPortablePaths(unittest.TestCase):
    def test_pack_portable_paths(self):
        with TemporaryDirectory() as d:
            Path(d, 'art').mkdir()
            Path(d, 'art', 'logo.png').touch()
            paths = ['art', './art/logo.png', 'art\\logo.png']
            self.assertEqual(pack_addon.collect(d, paths), ['art/logo.png'])
