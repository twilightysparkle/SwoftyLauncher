import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import pack_addon


class PackRegistry(unittest.TestCase):
    def test_pack_registry(self):
        with TemporaryDirectory() as d:
            folder = Path(d, 'registry', 'teams')
            folder.mkdir(parents=True)
            (folder / 'assets.json').write_text('{"image":"badge.png"}')
            Path(d, 'badge.png').touch()
            self.assertEqual(pack_addon.data_paths(d), ['badge.png'])
